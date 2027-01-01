//! A moving picture drawn one to one ([`Animated`]): on each of the
//! window's redraws while it's in view, the frame of the core's picture
//! that has fallen due, from its [`Player`].

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use backcord_core::chat::Picture as CorePicture;
use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{Handle, Id},
        layout, mouse, renderer,
        widget::Tree,
    },
    window,
};

use crate::{
    pictures::{Player, budget, decode_later, decode_spent, decode_threads, shared},
    swaps,
    widgets::{Renderer, draw_picture_in},
};

/// The most bytes of players no longer shown that [`Players`] keeps, each
/// at the frame it was at with what it kept of its frames, to go on from
/// there when they show again: a list scrolled away and back, a pointer
/// going back over a Shop's card.
const RESTING_BYTES: usize = 32 * 1024 * 1024;
/// How long it keeps them. They go though no view is built and nothing plays
/// from then on, as in the tray ([`let_go`]).
const RESTING: Duration = Duration::from_secs(30);
/// How long after the oldest's time is up they're let go of, so those that
/// left one after another go together.
const TOGETHER: Duration = Duration::from_secs(1);

/// How often the budget over all moving pictures is looked at again.
const BALANCE: Duration = Duration::from_secs(1);
/// The time between two of the screen's own frames where it doesn't say, at
/// 60 a second.
const REFRESH: Duration = Duration::from_micros(16_667);

/// The shortest beat moving pictures are brought onto ([`beat`]), and the
/// least time their player shows a frame, in milliseconds.
const LEAST_BEAT: u32 = 10;

/// The time every frame of a picture with these `delays` lasts a whole
/// number of, which its frames may all fall due on; none for one whose
/// delays share less than [`LEAST_BEAT`].
fn beat(delays: &[u32]) -> Option<Duration> {
    let shared = delays.iter().fold(0, |shared, delay| {
        let (mut shared, mut left) = (shared, (*delay).max(LEAST_BEAT));
        while left > 0 {
            (shared, left) = (left, shared % left);
        }
        shared
    });
    (shared >= LEAST_BEAT).then(|| Duration::from_millis(u64::from(shared)))
}

/// How far, in ns, to move a frame due at `due` towards the nearest of the
/// beats counted from `began`: a sixteenth of one at the most, so nothing
/// shows of it, and a picture is on the beat within eight frames.
fn towards_beat(due: Instant, began: Instant, beat: Duration) -> i64 {
    let beat = i64::try_from(beat.as_nanos()).unwrap_or(i64::MAX).max(1);
    let since = due.saturating_duration_since(began).as_nanos();
    let past = i64::try_from(since % u128::from(beat.unsigned_abs())).unwrap_or(0);
    let away = if past > beat / 2 { beat - past } else { -past };
    let most = (beat / 16).max(1);
    away.clamp(-most, most)
}

/// `at`, moved by so many ns.
fn moved(at: Instant, by: i64) -> Instant {
    let length = Duration::from_nanos(by.unsigned_abs());
    if by < 0 {
        at.checked_sub(length).unwrap_or(at)
    } else {
        at + length
    }
}

/// A moving picture on screen: its decoder, made on the first redraw that
/// finds it in view, and the frame showing.
pub struct Playing {
    player: Option<Player>,
    frame: Option<Handle>,
    /// The picture's own first frame, for one with no still to show until
    /// its player has a frame.
    first: Option<Handle>,
    /// Where its player starts, once made: the frame and pass the picture
    /// was at at another size.
    from: Option<(usize, u32)>,
    /// How much later than its player says its frames show, in ns, to fall
    /// due with other pictures' ([`towards_beat`]).
    late: i64,
    /// The beat its frames share, once it has a player ([`beat`]).
    beat: Option<Duration>,
}

/// How many of the frames last given out to stand in for a still
/// ([`Players::frame_of`]) are known as such.
const LENT: usize = 64;

/// A moving picture by its core picture and the size in the display's
/// pixels its frames are made at.
pub type PlayKey = (usize, u32, u32);

/// Moving pictures playing, one player for each picture and size however
/// many places show it, and those the view being built shows: the others'
/// players rest as each view ends ([`Resting`]). Shared with what a window
/// notes it drew, for frames of new pictures alone ([`crate::swaps`]).
#[derive(Default)]
pub struct Players(Rc<Shared>);

impl std::ops::Deref for Players {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}

/// What [`Players`] holds.
#[derive(Default)]
pub struct Shared {
    playing: RefCell<HashMap<PlayKey, Playing>>,
    shown: RefCell<HashSet<PlayKey>>,
    /// The display's pixels for each unit pictures are laid out in, as
    /// [`Self::at_scale`] last heard; 0 before.
    scale: Cell<f32>,
    /// While set, the moving pictures made play thriftily
    /// ([`Player::thrifty`]) with this gap between frames.
    thrift: Cell<Option<Duration>>,
    /// The players no longer shown, which another thread lets go of when
    /// their time is up.
    resting: Arc<Mutex<Resting>>,
    /// One frame in how many the small pictures show ([`budget`]); 0 before
    /// the first.
    every: Cell<usize>,
    /// How many times in a row the threads that decode were found full, and
    /// whether Game Mode was on as they were last looked at.
    over: Cell<u32>,
    gamed: Cell<bool>,
    /// When the budget was last looked at, and the decoding done by then.
    balanced: Cell<Option<(Instant, u64)>>,
    /// The time between two of the screen's frames, once asked.
    refresh: Cell<Option<Duration>>,
    /// The moving pictures made now lie under a screen over the whole
    /// window ([`Self::cover`]).
    covered: Cell<bool>,
    /// The main view is being built; what's made outside it is another
    /// window's, kept through the next main view.
    viewing: Cell<bool>,
    elsewhere: RefCell<HashSet<PlayKey>>,
    /// The frames given out to stand still somewhere, the oldest first.
    lent: RefCell<VecDeque<Id>>,
}

/// Players no longer shown, the longest gone first, at most
/// [`RESTING_BYTES`] of them and each for [`RESTING`]: nothing decodes for
/// them past the few frames they hold ready. A player holds its picture, so
/// no other takes its address.
#[derive(Default)]
struct Resting {
    kept: Vec<Rested>,
    bytes: usize,
    /// A look at them is on its way ([`look_later`]).
    looked_at: bool,
}

struct Rested {
    key: PlayKey,
    playing: Playing,
    since: Instant,
    bytes: usize,
}

impl Resting {
    fn keep(&mut self, key: PlayKey, playing: Playing, now: Instant) {
        let Some(bytes) = playing.player.as_ref().map(Player::bytes) else {
            return;
        };
        // One as large as them all would push out every other, then itself.
        if bytes > RESTING_BYTES {
            return;
        }
        drop(self.take(key));
        self.bytes += bytes;
        self.kept.push(Rested {
            key,
            playing,
            since: now,
            bytes,
        });
        drop(self.settle(now));
    }

    /// The one of `key`, taken out to play.
    fn take(&mut self, key: PlayKey) -> Option<Playing> {
        let at = self.kept.iter().position(|rested| rested.key == key)?;
        let rested = self.kept.remove(at);
        self.bytes -= rested.bytes;
        Some(rested.playing)
    }

    /// Those gone too long, or that take too much, the oldest first, go:
    /// they're given back, to drop once this is no longer locked.
    fn settle(&mut self, now: Instant) -> Vec<Rested> {
        let mut gone = Vec::new();
        while self.kept.first().is_some_and(|oldest| {
            self.bytes > RESTING_BYTES || now.saturating_duration_since(oldest.since) > RESTING
        }) {
            let rested = self.kept.remove(0);
            self.bytes -= rested.bytes;
            gone.push(rested);
        }
        gone
    }

    fn clear(&mut self) {
        self.kept.clear();
        self.bytes = 0;
    }
}

/// Players no longer shown, locked.
fn locked(resting: &Mutex<Resting>) -> MutexGuard<'_, Resting> {
    resting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at `resting` once `after` has gone by, on a thread that decodes:
/// a window that stands still builds no view, and one in the tray plays
/// nothing. Whether it will.
fn look_later(resting: &Arc<Mutex<Resting>>, after: Duration) -> bool {
    let resting = Arc::downgrade(resting);
    decode_later(after, move || {
        if let Some(resting) = resting.upgrade() {
            let_go(&resting, Instant::now());
        }
    })
}

/// Lets go of the players resting for too long at `now`, and looks at any
/// others when their time is up.
fn let_go(resting: &Arc<Mutex<Resting>>, now: Instant) {
    let mut kept = locked(resting);
    let gone = kept.settle(now);
    let next = kept
        .kept
        .first()
        .map(|oldest| (oldest.since + RESTING).saturating_duration_since(now) + TOGETHER);
    kept.looked_at = next.is_some();
    drop(kept);
    drop(gone);
    if let Some(after) = next
        && !look_later(resting, after)
    {
        locked(resting).looked_at = false;
    }
}

/// How many frames a second the main screen shows, when it says.
#[cfg(windows)]
fn screen_rate() -> Option<u32> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDC(window: *mut c_void) -> *mut c_void;
        fn ReleaseDC(window: *mut c_void, screen: *mut c_void) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetDeviceCaps(screen: *mut c_void, index: i32) -> i32;
    }
    const VREFRESH: i32 = 116;
    // SAFETY: no window means the whole screen; its context is used only
    // when there is one, and given back once.
    let rate = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let rate = GetDeviceCaps(screen, VREFRESH);
        ReleaseDC(std::ptr::null_mut(), screen);
        rate
    };
    // 0 and 1 stand for the screen's default, which isn't said.
    u32::try_from(rate).ok().filter(|rate| *rate >= 24)
}

#[cfg(not(windows))]
fn screen_rate() -> Option<u32> {
    None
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
        self.viewing.set(true);
    }

    /// Until the guard drops, the moving pictures made show a frame at most
    /// every `gap` and replay their frames rather than decode them again
    /// ([`Player::thrifty`]).
    pub fn thrifty(&self, gap: Duration) -> Thrifty<'_> {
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

    /// Once a second, whether the threads that decode keep up, and if they
    /// don't, how many frames the small pictures leave out ([`budget`]);
    /// every one, in Game Mode. And how often the screen shows a frame, as
    /// the window may have gone to another or its settings changed.
    fn balance(&self, now: Instant) {
        let spent = decode_spent();
        let Some((at, before)) = self.balanced.get() else {
            self.balanced.set(Some((now, spent)));
            self.ask_refresh();
            return;
        };
        let took = now.saturating_duration_since(at);
        if took < BALANCE {
            return;
        }
        self.balanced.set(Some((now, spent)));
        self.ask_refresh();
        // Microseconds of decoding over those the threads had, in hundredths.
        let had = (took.as_micros() as u64).max(1) * decode_threads() as u64;
        let load = spent.saturating_sub(before) * 100 / had;
        let over = if load > budget::FULL {
            self.over.get() + 1
        } else {
            0
        };
        let game = backcord_iced_kit::widgets::game_mode();
        // Out of Game Mode, every frame shows again at once.
        let was = if self.gamed.replace(game) && !game {
            1
        } else {
            self.every.get().max(1)
        };
        let every = budget::every(was, load, over, game);
        // Another step waits as long as the first.
        self.over
            .set(if over >= budget::PATIENCE { 0 } else { over });
        self.every.set(every);
        for player in self
            .playing
            .borrow_mut()
            .values_mut()
            .filter_map(|entry| entry.player.as_mut())
        {
            player.show_every(if player.small() {
                budget::small(every, backcord_iced_kit::widgets::sparing())
            } else if game {
                every
            } else {
                1
            });
        }
    }

    fn ask_refresh(&self) {
        let asked = screen_rate().map(|rate| Duration::from_secs(1) / rate);
        self.refresh.set(asked);
    }

    /// When a redraw for a frame `due` then is asked for, at one at `now`:
    /// as it falls due, but never before the screen shows another frame, so
    /// however many pictures play, those due between two of the screen's
    /// frames cost one redraw, on the screen's own clock. A little early,
    /// for a window that waits for the screen not to miss one now and then.
    fn paced(&self, due: Instant, now: Instant) -> Instant {
        due.max(now + self.refresh.get().unwrap_or(REFRESH) * 15 / 16)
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
        self.shows(animated)
    }

    /// `picture` playing at its own pixels, stretched over `at`, whose size
    /// may change with each view, as a picture being zoomed: one player
    /// serves them all.
    pub fn zoomed(&self, picture: &Arc<CorePicture>, size: Size, at: Rectangle) -> Animated<'_> {
        let mut animated = Animated::new(picture.clone(), size, at, true, self);
        animated.pixels = (picture.width, picture.height);
        self.shows(animated)
    }

    /// What `picture` shows as [`Self::animated`] plays it at `at` across.
    pub fn showing(&self, picture: &Arc<CorePicture>, at: Size) -> Showing {
        let shown = (at.width as u32, at.height as u32);
        let (width, height) = frame_size((picture.width, picture.height), shown, self.scale.get());
        Showing {
            players: Rc::downgrade(&self.0),
            key: (Arc::as_ptr(picture) as usize, width, height),
        }
    }

    /// Puts `frame` where `showing` has the one it shows.
    #[cfg(test)]
    pub(crate) fn put(&self, showing: &Showing, frame: Handle) {
        let mut playing = self.playing.borrow_mut();
        let entry = playing.entry(showing.key).or_insert(Playing {
            player: None,
            frame: None,
            first: None,
            from: None,
            late: 0,
            beat: None,
        });
        entry.frame = Some(frame);
    }

    /// Notes that the view being built shows `animated`.
    fn shows<'a>(&self, mut animated: Animated<'a>) -> Animated<'a> {
        animated.thrift = self.thrift.get();
        animated.covered = self.covered.get();
        let key = animated.key();
        self.shown.borrow_mut().insert(key);
        if !self.viewing.get() {
            self.elsewhere.borrow_mut().insert(key);
        }
        // Back in view, it goes on from the frame it was at.
        let mut playing = self.playing.borrow_mut();
        if playing.get(&key).is_none_or(|entry| entry.player.is_none())
            && let Some(rested) = locked(&self.resting).take(key)
        {
            playing.insert(key, rested);
        }
        drop(playing);
        animated
    }

    /// Keeps `picture`'s players, each at the frame it's showing, through
    /// a view that shows the picture but not them: the picture viewer
    /// zoomed in with animations off, which draws its still, and which
    /// zooming back out shows at once.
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
        let mut lent = self.lent.borrow_mut();
        if !lent.contains(&frame.id()) {
            if lent.len() == LENT {
                lent.pop_front();
            }
            lent.push_back(frame.id());
        }
        Some(frame.clone())
    }

    /// A view was built: the players of what it didn't show rest. A picture
    /// it shows at a new size (the window zoomed or resized) keeps the
    /// frame it was at, stretched, until its player at that size has one,
    /// which goes on from there: its place never goes bare meanwhile, nor
    /// does it start over.
    pub fn end(&self) {
        self.viewing.set(false);
        let elsewhere = self.elsewhere.take();
        let shown = self.shown.borrow();
        let mut playing = self.playing.borrow_mut();
        let mut resting = locked(&self.resting);
        let now = Instant::now();
        drop(resting.settle(now));
        let gone: Vec<PlayKey> = playing
            .keys()
            .filter(|&key| !shown.contains(key) && !elsewhere.contains(key))
            .copied()
            .collect();
        for key in gone {
            let Some(entry) = playing.remove(&key) else {
                continue;
            };
            let place = match &entry.player {
                Some(player) => player.place(),
                None => entry.from,
            };
            // The picture is the one that went: its player holds it, or the
            // one it came from did in the view before this one.
            let mut resized = false;
            if let Some(frame) = &entry.frame {
                for new in shown.iter().filter(|new| new.0 == key.0) {
                    playing.entry(*new).or_insert_with(|| {
                        resized = true;
                        Playing {
                            player: None,
                            frame: Some(frame.clone()),
                            first: None,
                            from: place,
                            late: 0,
                            beat: None,
                        }
                    });
                }
            }
            if !resized {
                resting.keep(key, entry, now);
            }
        }
        if !resting.kept.is_empty() && !resting.looked_at {
            resting.looked_at = look_later(&self.resting, RESTING + TOGETHER);
        }
    }

    /// Every player goes.
    pub fn clear(&self) {
        self.playing.borrow_mut().clear();
        self.shown.borrow_mut().clear();
        locked(&self.resting).clear();
    }

    /// The bytes of the frames kept and decoded ahead for the pictures that
    /// play, and how many play; then the same of those no longer shown.
    pub fn held(&self) -> [(usize, usize); 2] {
        let frames = |playing: &Playing| playing.player.as_ref().map_or(0, Player::frame_bytes);
        let (playing, resting) = (self.playing.borrow(), locked(&self.resting));
        [
            (playing.values().map(frames).sum(), playing.len()),
            (
                resting
                    .kept
                    .iter()
                    .map(|rested| frames(&rested.playing))
                    .sum(),
                resting.kept.len(),
            ),
        ]
    }

    /// The bytes of the players kept for pictures no longer shown.
    #[cfg(test)]
    pub fn resting_bytes(&self) -> usize {
        locked(&self.resting).bytes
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

/// The frame a moving picture shows, whenever asked: for what reads it or
/// draws it elsewhere than in its place, as it plays. Holds no player.
#[derive(Clone)]
pub struct Showing {
    players: Weak<Shared>,
    key: PlayKey,
}

impl Showing {
    /// None until its player's first.
    pub fn frame(&self) -> Option<Handle> {
        let players = self.players.upgrade()?;
        let playing = players.playing.borrow();
        playing.get(&self.key)?.frame.clone()
    }

    /// Whether it's `picture` that plays.
    pub fn is(&self, picture: &Arc<CorePicture>) -> bool {
        self.key.0 == Arc::as_ptr(picture) as usize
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
    /// What of it is outside its layout isn't drawn.
    cut: bool,
    players: &'a Players,
    /// It lies under a screen over the whole window, and rests.
    covered: bool,
    /// It plays thriftily, with this gap.
    thrift: Option<Duration>,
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
            cut: false,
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

    /// Drawn no further than its layout, which it may be larger than.
    pub fn cut(mut self) -> Self {
        self.cut = true;
        self
    }

    pub fn key(&self) -> PlayKey {
        (
            Arc::as_ptr(&self.picture) as usize,
            self.pixels.0,
            self.pixels.1,
        )
    }

    /// What it shows, whenever asked.
    pub fn showing(&self) -> Showing {
        Showing {
            players: Rc::downgrade(&self.players.0),
            key: self.key(),
        }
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
        if let Some(due) = self.ask(layout.position(), viewport, *now) {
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
        self.ask(at, viewport, now)
    }

    fn draw(&self, renderer: &mut Renderer, at: Point) {
        self.paint(renderer, at);
    }
}

/// A picture playing in a window drawn before, whose frames go in it by
/// themselves ([`crate::swaps`]): held only as long as its players are.
struct Played {
    players: Weak<Shared>,
    key: PlayKey,
}

impl swaps::Source for Played {
    fn step(&self, now: Instant) -> swaps::Step {
        self.players
            .upgrade()
            .and_then(|players| Players(players).advance(self.key, now))
            .map_or(swaps::Step::Whole, swaps::Step::Next)
    }

    fn ready(&self) -> bool {
        self.players.upgrade().is_some_and(|players| {
            let playing = players.playing.borrow();
            let player = playing
                .get(&self.key)
                .and_then(|entry| entry.player.as_ref());
            player.is_some_and(Player::ready)
        })
    }

    fn shown(&self) -> Option<Handle> {
        let players = self.players.upgrade()?;
        let playing = players.playing.borrow();
        let entry = playing.get(&self.key)?;
        entry.player.as_ref()?;
        entry.frame.clone()
    }
}

impl Players {
    /// The picture of `key`, playing, at a redraw at `now`: the frame that
    /// fell due is made, and when the next falls due is said. None for one
    /// with no player.
    fn advance(&self, key: PlayKey, now: Instant) -> Option<Option<Instant>> {
        self.balance(now);
        let mut playing = self.playing.borrow_mut();
        let entry = playing.get_mut(&key)?;
        let player = entry.player.as_mut()?;
        // The frame nearest to this one of the screen's: what falls due
        // sooner than halfway to its next shows now.
        let half = self.refresh.get().unwrap_or(REFRESH) / 2;
        if let Some(due) = player.due().map(|due| moved(due, entry.late))
            && due <= now + half
            && let Some(frame) = player.next_frame(moved(due.max(now), -entry.late))
        {
            // In the renderer's order and fitted to the size drawn already,
            // so it's copied in one to one.
            entry.frame = Some(frame);
            entry.first = None;
            // Each picture began when it happened to: left so, a few of them
            // fall due at every frame of the screen, and each redraws the
            // window. On one beat, those as fast share their redraws.
            if let Some(beat) = entry.beat
                && let Some(due) = player.due()
            {
                let began = backcord_iced_kit::widgets::motion::began();
                entry.late += towards_beat(moved(due, entry.late), began, beat);
            }
        }
        Some(
            player
                .due()
                .map(|due| self.paced(moved(due, entry.late), now)),
        )
    }
}

impl Animated<'_> {
    /// As [`Self::step`], with the next frame asked for as one of new
    /// pictures alone where the window can show it so ([`crate::swaps`]);
    /// else given back, to ask the window for a redraw.
    fn ask(&self, origin: Point, viewport: &Rectangle, now: Instant) -> Option<Instant> {
        let due = self.step(origin, viewport, now)?;
        swaps::asks(|| self.name(), due)
    }

    fn name(&self) -> swaps::Name {
        swaps::Name::Player(Rc::as_ptr(&self.players.0) as usize, self.key())
    }

    /// Its frames as they fall due, for what paints them itself in a part of
    /// its window ([`crate::widgets::parts`]) and asks for them through
    /// [`Self::step`]; none before that made its player, or while it's
    /// covered.
    pub(crate) fn frames(&self) -> Option<Rc<dyn swaps::Source>> {
        let key = self.key();
        let playing = self.players.playing.borrow();
        let plays = playing
            .get(&key)
            .is_some_and(|entry| entry.player.is_some());
        if !plays || self.covered {
            return None;
        }
        Some(Rc::new(Played {
            players: Rc::downgrade(&self.players.0),
            key,
        }))
    }

    /// A redraw at `now`, laid out at `origin`: the frame that fell due is
    /// made, and when the next falls due is said. One out of `viewport`, or
    /// covered, makes nothing and asks for nothing.
    pub(crate) fn step(
        &self,
        origin: Point,
        viewport: &Rectangle,
        now: Instant,
    ) -> Option<Instant> {
        // Rows built in the margin around the viewport don't play.
        let bounds = self.at + Vector::new(origin.x, origin.y);
        if self.covered || !bounds.intersects(viewport) {
            return None;
        }
        let key = self.key();
        let mut playing = self.players.playing.borrow_mut();
        let made = playing
            .get(&key)
            .is_some_and(|entry| entry.player.is_some());
        if !made {
            let mut player = Player::drawn(&self.picture, self.pixels, self.cover)?;
            if let Some(gap) = self.thrift {
                player = player.thrifty(gap);
            }
            if self.forever {
                player = player.forever();
            }
            let entry = playing.entry(key).or_insert(Playing {
                player: None,
                frame: None,
                first: None,
                from: None,
                late: 0,
                beat: None,
            });
            if let Some(place) = entry.from.take() {
                player = player.resumed(place);
            }
            if player.small() {
                player.show_every(budget::small(
                    self.players.every.get(),
                    backcord_iced_kit::widgets::sparing(),
                ));
            }
            entry.player = Some(player);
            let animation = self.picture.animation.as_ref();
            entry.beat = animation.and_then(|animation| beat(&animation.delays));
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
        drop(playing);
        self.players.advance(key, now).flatten()
    }

    /// The frame showing, or the still until there is one, laid out at
    /// `origin`.
    fn paint(&self, renderer: &mut Renderer, origin: Point) {
        let bounds = self.at + Vector::new(origin.x, origin.y);
        let Some(frame) = self.frame() else {
            return swaps::drew_otherwise(self.name());
        };
        let room = if self.cut {
            Rectangle::new(origin, self.size)
        } else {
            bounds
        };
        draw_picture_in(renderer, &frame, bounds, room, self.radius, self.opacity);
        // Its own frame, which no still of it stands at elsewhere: the next
        // may take its place alone.
        let own = {
            let playing = self.players.playing.borrow();
            playing
                .get(&self.key())
                .is_some_and(|entry| entry.player.is_some() && entry.frame.is_some())
        };
        if own && !self.players.lent.borrow().contains(&frame.id()) {
            swaps::drew(self.name(), &frame, || {
                Rc::new(Played {
                    players: Rc::downgrade(&self.players.0),
                    key: self.key(),
                })
            });
        } else {
            swaps::drew_otherwise(self.name());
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

    /// However a moving picture's place changes size, hides, comes back or
    /// slows down, it never stops for good.
    #[test]
    fn a_moving_picture_never_stops_for_good() {
        let mut seed = 7u64;
        let mut pick = move |most: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % most
        };
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(2000.0, 2000.0));
        for name in ["hello.gif", "dance.webp", "party.webp", "spin.webp"] {
            let file = format!(
                "{}/../../testing/fixtures/gifs/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let picture =
                backcord_core::chat::decode_picture_at(std::path::Path::new(&file), 160, 160)
                    .expect("decoded");
            let picture = Arc::new(picture);
            let players = Players::default();
            let mut now = Instant::now();
            let (mut side, mut hidden, mut last, mut since) = (80.0, false, None, 0);
            for turn in 0..6000 {
                let what = pick(60);
                match what {
                    0 | 1 => side = [32.0, 48.0, 80.0, 96.0, 124.0, 140.0, 160.0][pick(7) as usize],
                    2 => hidden = !hidden,
                    _ => {}
                }
                let size = Size::new(side, side);
                players.begin();
                let shown = (!hidden).then(|| {
                    players
                        .animated(&picture, size, Rectangle::with_size(size), true)
                        .forever()
                });
                players.end();
                if what == 3 {
                    let every = pick(5) as usize;
                    for entry in players.playing.borrow_mut().values_mut() {
                        if let Some(player) = &mut entry.player {
                            player.show_every(every);
                        }
                    }
                }
                let Some(shown) = shown else {
                    since = 0;
                    continue;
                };
                let due = shown.step(Point::ORIGIN, &viewport, now);
                let due = due.unwrap_or_else(|| panic!("{name} stopped at turn {turn}"));
                let frame = shown.frame().map(|frame| frame.id());
                since = if frame == last { since + 1 } else { 0 };
                last = frame;
                assert!(since < 400, "{name} stands still at turn {turn}");
                if since > 2 {
                    std::thread::sleep(Duration::from_micros(300));
                }
                now = due.max(now + Duration::from_millis(1 + pick(20)));
            }
        }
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

    /// Scrolled away and back, a picture goes on from the frame it was at,
    /// and nothing of it is decoded again; one gone too long is let go of.
    #[test]
    fn a_picture_scrolled_away_and_back_goes_on() {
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
        let show = || {
            players.begin();
            let shown = players
                .animated(&picture, size, Rectangle::with_size(size), false)
                .forever();
            players.end();
            shown
        };
        let hide = || {
            players.begin();
            players.end();
        };
        let place = |key: &PlayKey| {
            let playing = players.playing.borrow();
            let player = playing.get(key).and_then(|entry| entry.player.as_ref());
            player.and_then(Player::place)
        };
        let shown = show();
        let key = shown.key();
        let started = Instant::now();
        let mut now = started;
        while place(&key).is_none_or(|(frame, _)| frame < 2) {
            now = shown.step(Point::ORIGIN, &viewport, now).unwrap_or(now);
            assert!(started.elapsed() < Duration::from_secs(10), "it plays");
            std::thread::sleep(Duration::from_millis(1));
        }
        let (was, frame) = (place(&key), shown.frame().map(|frame| frame.id()));
        hide();
        assert!(players.is_empty(), "it plays no more");
        assert!(players.resting_bytes() > 0);
        let back = show();
        assert_eq!(place(&key), was, "where it was");
        assert_eq!(back.frame().map(|frame| frame.id()), frame, "nor bare");
        assert_eq!(players.resting_bytes(), 0, "taken to play");
        hide();
        assert!(locked(&players.resting).looked_at, "a look is on its way");
        // It comes in a window that builds no view and plays nothing.
        let_go(&players.resting, Instant::now());
        assert!(players.resting_bytes() > 0, "not yet");
        assert!(locked(&players.resting).looked_at, "it's looked at again");
        let_go(&players.resting, Instant::now() + RESTING + TOGETHER);
        assert_eq!(players.resting_bytes(), 0, "gone too long");
        assert!(!locked(&players.resting).looked_at, "nothing left to");
    }

    /// However many pictures play, no redraw is asked for before the screen
    /// shows another frame, and none later than its frame falls due.
    #[test]
    fn redraws_keep_the_screens_own_pace() {
        let players = Players::default();
        let ms = Duration::from_millis;
        let now = Instant::now();
        players.refresh.set(Some(ms(16)));
        for due in 0..15 {
            assert_eq!(players.paced(now + ms(due), now), now + ms(15));
        }
        assert_eq!(players.paced(now + ms(20), now), now + ms(20));
        players.refresh.set(Some(ms(4)));
        assert_eq!(players.paced(now + ms(20), now), now + ms(20));
        assert_eq!(players.paced(now + ms(5), now), now + ms(5), "at 250 Hz");
    }

    /// A hundred pictures of every pace, out of step with each other, cost
    /// the redraws of one: no more than the screen shows.
    #[test]
    fn a_hundred_pictures_redraw_once_a_frame_of_the_screen() {
        let players = Players::default();
        let ms = Duration::from_millis;
        players.refresh.set(Some(ms(16)));
        let start = Instant::now();
        let mut due: Vec<Instant> = (0..100).map(|at| start + ms(at % 50)).collect();
        let (mut now, mut redraws) = (start, 0);
        while now < start + ms(960) {
            redraws += 1;
            let mut next = now + ms(1000);
            for (at, due) in due.iter_mut().enumerate() {
                while *due <= now + ms(8) {
                    *due += ms(20 + at as u64 % 60);
                }
                next = next.min(players.paced(*due, now));
            }
            assert!(next - now >= ms(15));
            now = next;
        }
        assert!(
            (55..=64).contains(&redraws),
            "{redraws} in 60 of the screen's"
        );
    }

    /// Sixteen pictures of three paces, each begun when it happened to, come
    /// to share their redraws, and none is ever moved by more than a
    /// sixteenth of its frame's time.
    #[test]
    fn pictures_begun_apart_come_to_redraw_together() {
        let ms = Duration::from_millis;
        let began = Instant::now();
        let delays = [40_u32, 50, 100];
        let mut due: Vec<(Instant, u32)> = (0..16_u64)
            .map(|at| (began + ms(1000 + at * 37), delays[at as usize % 3]))
            .collect();
        let mut redraws = std::collections::BTreeSet::new();
        for (due, delay) in &mut due {
            let beat = beat(&[*delay, *delay]).expect("a beat");
            assert_eq!(beat, ms(u64::from(*delay)));
            while *due < began + ms(5000) {
                let by = towards_beat(*due, began, beat);
                assert!(by.unsigned_abs() <= beat.as_nanos() as u64 / 16);
                *due = moved(*due, by) + beat;
                if *due >= began + ms(4000) && *due < began + ms(5000) {
                    redraws.insert(*due);
                }
            }
        }
        // 25 and 20 a second, five of them at once; those of 100 ms are all
        // among the 20. Apart, they'd be up to 300.
        assert_eq!(redraws.len(), 40);
    }

    #[test]
    fn a_beat_is_what_every_delay_is_made_of() {
        let ms = Duration::from_millis;
        assert_eq!(beat(&[60, 90, 30]), Some(ms(30)));
        assert_eq!(beat(&[0, 40]), Some(ms(10)), "shown for 10 at the least");
        assert_eq!(beat(&[33, 33, 34]), None, "left as it falls");
        assert_eq!(beat(&[]), None);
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
        let from = players.playing.borrow()[&zoomed.key()].from;
        assert!(from.is_some(), "to go on from");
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
