//! BACKCORD port: a large picture's own texture, kept for the next one of
//! its size. A video is a new picture every frame: in the shared atlas, each
//! took a layer (cut into pieces past its size), and a stream made it grow
//! and copy itself. Here a texture of the video's exact size takes one frame
//! after another: once a picture took another's place in the order they're
//! drawn in, the next one there is written over it. Two pictures show to know
//! that by, so a video has a second texture for its first frames alone.

use crate::core::Size;
use crate::core::image;
use crate::image::atlas::{self, Atlas};

use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A picture of at least so many bytes (640 by 360) has its own texture;
/// smaller ones are many, and share the atlas, which draws them at once.
const LEAST_BYTES: usize = 640 * 360 * 4;

/// How long a texture no picture is in waits for the next.
const KEPT_FOR: Duration = Duration::from_secs(2);

/// Whether a picture has a texture of its own: a large one, or one that an
/// atlas layer would cut into pieces.
fn apart(width: u32, height: u32, bytes: usize) -> bool {
    bytes >= LEAST_BYTES
        || width > atlas::DEFAULT_SIZE
        || height > atlas::DEFAULT_SIZE
}

pub struct Frames {
    backend: wgpu::Backend,
    layout: wgpu::BindGroupLayout,
    pool: Pool<Atlas>,
}

impl Frames {
    pub fn new(backend: wgpu::Backend, layout: wgpu::BindGroupLayout) -> Self {
        Self {
            backend,
            layout,
            pool: Pool::default(),
        }
    }

    /// The picture `id` is drawn in this frame, from its texture here if it
    /// has one.
    pub fn draws(&mut self, id: image::Id) {
        self.pool.draws(id);
    }

    /// A picture that was written over since the last time asked: nothing is
    /// left of it here.
    pub fn written_over(&mut self) -> Option<image::Id> {
        self.pool.written_over.pop()
    }

    /// Uploads `pixels` to a texture of its own, with its bind group; none
    /// for a picture that goes in the atlas.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        id: image::Id,
        (width, height): (u32, u32),
        pixels: &[u8],
    ) -> Option<(atlas::Entry, Arc<wgpu::BindGroup>)> {
        let most = device.limits().max_texture_dimension_2d;
        if width == 0
            || height == 0
            || width > most
            || height > most
            || !apart(width, height, pixels.len())
        {
            return None;
        }

        let size = Size::new(width, height);
        // The GPU has drawn the last frame from it before it copies this one
        // in: they're in one queue, in this order.
        let before = self.pool.before(size).map(|mut texture| {
            texture.clear();
            texture
        });
        let moves = before.is_some();
        let mut texture =
            before.or_else(|| self.pool.take(size)).unwrap_or_else(|| {
                Atlas::exactly(
                    device,
                    self.backend,
                    self.layout.clone(),
                    width,
                    height,
                )
            });
        let entry =
            texture.upload(device, encoder, belt, width, height, pixels)?;
        let bind_group = texture.bind_group().clone();
        self.pool.hold(id, size, texture, moves);

        Some((entry, bind_group))
    }

    /// At a frame's end, before the others are given back: the videos it
    /// didn't draw, a stream or a camera that ended, let go of their
    /// textures at once. Whether there was one; [`Self::written_over`] says
    /// which.
    pub fn ended(&mut self) -> bool {
        self.pool.ended()
    }

    /// The picture `id` is drawn no more: its texture waits for the next.
    /// Whether it had one here.
    pub fn give_back(&mut self, id: image::Id, now: Instant) -> bool {
        self.pool.give_back(id, now, Atlas::clear)
    }

    /// Lets go of the textures no picture came for.
    pub fn trim(&mut self, now: Instant) {
        self.pool.trim(now);
    }

    /// When those still waiting for one go, if a frame ends by then; none
    /// when nothing worth one waits.
    pub fn waits(&self) -> Option<Instant> {
        self.pool.waits()
    }
}

struct Waiting<T> {
    size: Size<u32>,
    texture: T,
    since: Instant,
}

/// A texture with a picture in it.
struct Held<T> {
    size: Size<u32>,
    texture: T,
    /// The frame it was made in, the last it was drawn in, and its place
    /// among that one's large pictures.
    made: u64,
    drawn: u64,
    turn: usize,
    /// It took the place of another of its size, as a video's frames do: the
    /// next one there is written over it.
    moves: bool,
}

/// The textures pictures are in, and those waiting for one, oldest first.
struct Pool<T> {
    held: FxHashMap<image::Id, Held<T>>,
    waiting: Vec<Waiting<T>>,
    /// The frame being drawn, and how many of these pictures it drew so far.
    frame: u64,
    turn: usize,
    written_over: Vec<image::Id>,
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Self {
            held: FxHashMap::default(),
            waiting: Vec::new(),
            frame: 0,
            turn: 0,
            written_over: Vec::new(),
        }
    }
}

impl<T> Pool<T> {
    fn draws(&mut self, id: image::Id) {
        if let Some(held) = self.held.get_mut(&id)
            && held.drawn != self.frame
        {
            held.drawn = self.frame;
            held.turn = self.turn;
            self.turn += 1;
        }
    }

    /// The texture of the video's frame that was drawn where the next
    /// picture is about to be, not drawn in this frame. Were it a picture
    /// still to come in this frame, the order having changed, it's uploaded
    /// again from its own pixels.
    fn before(&mut self, size: Size<u32>) -> Option<T> {
        let id = self.held.iter().find_map(|(id, held)| {
            (held.moves
                && held.size == size
                && held.turn == self.turn
                && held.drawn != self.frame)
                .then_some(*id)
        })?;
        self.written_over.push(id);
        self.held.remove(&id).map(|held| held.texture)
    }

    fn take(&mut self, size: Size<u32>) -> Option<T> {
        let at = self.waiting.iter().position(|free| free.size == size)?;
        Some(self.waiting.remove(at).texture)
    }

    /// Keeps the `texture` the picture `id` was just written to, drawn next.
    fn hold(
        &mut self,
        id: image::Id,
        size: Size<u32>,
        texture: T,
        moves: bool,
    ) {
        let held = Held {
            size,
            texture,
            made: self.frame,
            drawn: self.frame,
            turn: self.turn,
            moves,
        };
        self.turn += 1;
        let _ = self.held.insert(id, held);
    }

    /// A video that moves on elsewhere in the order, or whose next frame was
    /// just made, isn't one that ended: its texture goes as a still's does.
    fn ended(&mut self) -> bool {
        let frame = self.frame;
        let moved: Vec<Size<u32>> = self
            .held
            .values()
            .filter(|held| held.made == frame)
            .map(|held| held.size)
            .collect();
        let before = self.written_over.len();
        self.held.retain(|id, held| {
            let ended = held.moves
                && held.drawn != frame
                && !moved.contains(&held.size);
            if ended {
                self.written_over.push(*id);
            }
            !ended
        });
        self.written_over.len() > before
    }

    fn give_back(
        &mut self,
        id: image::Id,
        now: Instant,
        empty: impl FnOnce(&mut T),
    ) -> bool {
        let Some(Held {
            size,
            mut texture,
            turn,
            ..
        }) = self.held.remove(&id)
        else {
            return false;
        };
        // One made in this frame has its place.
        for next in self.held.values_mut() {
            if next.made == self.frame && next.size == size && next.turn == turn
            {
                next.moves = true;
            }
        }
        empty(&mut texture);
        self.waiting.push(Waiting {
            size,
            texture,
            since: now,
        });
        true
    }

    /// At a frame's end. No more wait than there are pictures drawn, each video leaving one a
    /// frame: a window dragged larger makes frames of a new size each time.
    fn trim(&mut self, now: Instant) {
        self.waiting
            .retain(|free| now.duration_since(free.since) < KEPT_FOR);
        let over = self.waiting.len().saturating_sub(self.held.len().max(1));
        drop(self.waiting.drain(..over));
        self.frame += 1;
        self.turn = 0;
    }

    fn waits(&self) -> Option<Instant> {
        let waiting = self.waiting.iter().map(|free| {
            let size = free.size;
            let bytes = u64::from(size.width) * u64::from(size.height) * 4;
            (bytes, free.since)
        });
        crate::settle::until(waiting, KEPT_FOR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> image::Id {
        image::Handle::from_rgba(1, 1, vec![0; 4]).id()
    }

    /// Draws `pictures` as a frame does, each from its texture or a new one,
    /// and lets go of those it didn't draw; how many it uploaded.
    fn frame(
        pool: &mut Pool<u32>,
        made: &mut u32,
        pictures: &[(image::Id, Size<u32>)],
        now: Instant,
    ) -> usize {
        let mut uploads = 0;
        for (id, size) in pictures {
            if pool.held.contains_key(id) {
                pool.draws(*id);
                continue;
            }
            uploads += 1;
            let before = pool.before(*size);
            let moves = before.is_some();
            let texture =
                before.or_else(|| pool.take(*size)).unwrap_or_else(|| {
                    *made += 1;
                    *made
                });
            pool.hold(*id, *size, texture, moves);
        }
        let _ = pool.ended();
        let gone: Vec<image::Id> = pool
            .held
            .keys()
            .filter(|id| pictures.iter().all(|(drawn, _)| drawn != *id))
            .copied()
            .collect();
        for id in gone {
            assert!(pool.give_back(id, now, |_| {}));
        }
        pool.trim(now);
        uploads
    }

    /// Two streams of one size beside a still: once they're under way, a
    /// texture each, and none is ever uploaded twice.
    #[test]
    fn a_video_is_written_over_its_last_frame() {
        let size = Size::new(1920, 1080);
        let mut pool = Pool::<u32>::default();
        let mut made = 0;
        let mut now = Instant::now();
        let still = (id(), size);
        let mut streams = [(id(), size), (id(), size)];
        for turn in 0..60 {
            let next = turn % 2;
            streams[next] = (id(), size);
            let uploads = frame(
                &mut pool,
                &mut made,
                &[streams[0], still, streams[1]],
                now,
            );
            if turn > 0 {
                assert_eq!(uploads, 1);
            }
            now += Duration::from_millis(100);
        }
        assert!(pool.waiting.is_empty(), "no second texture waits");
        assert_eq!(pool.held.len(), 3);
        assert!(pool.held[&streams[0].0].moves);
        assert!(!pool.held[&still.0].moves);
    }

    /// Pictures of one size scrolled down a row, a new one on top: only that
    /// one is uploaded, whoever was drawn first before.
    #[test]
    fn stills_scrolled_are_never_written_over() {
        let size = Size::new(800, 600);
        let mut pool = Pool::<u32>::default();
        let mut made = 0;
        let now = Instant::now();
        let mut shown: Vec<_> = (0..5).map(|_| (id(), size)).collect();
        assert_eq!(frame(&mut pool, &mut made, &shown, now), 5);
        shown.insert(0, (id(), size));
        assert_eq!(frame(&mut pool, &mut made, &shown, now), 1);
        assert!(pool.written_over.is_empty());
    }

    /// A stream that ends has no texture left after the first frame without
    /// it, the last it may have; a still beside it, and another stream of the
    /// same size, keep theirs.
    #[test]
    fn a_video_that_ends_lets_go_at_once() {
        let size = Size::new(1920, 1080);
        let mut pool = Pool::<u32>::default();
        let mut made = 0;
        let now = Instant::now();
        let still = (id(), size);
        let mut other = (id(), size);
        for _ in 0..5 {
            let stream = (id(), size);
            other = (id(), size);
            let _ = frame(&mut pool, &mut made, &[still, stream, other], now);
            assert_eq!(pool.held.len(), 3, "it goes on");
        }
        pool.written_over.clear();
        let later = now + KEPT_FOR;
        let _ = frame(&mut pool, &mut made, &[still, other], later);
        assert_eq!(pool.written_over.len(), 1, "it's uploaded again if drawn");
        assert_eq!(pool.held.len(), 2);
        assert!(pool.held.contains_key(&still.0));
        assert!(pool.held.contains_key(&other.0));
        assert!(pool.waiting.is_empty(), "none waits for another frame");
    }

    /// A closed picture's empty texture says when it goes, and a frame then
    /// leaves none waiting.
    #[test]
    fn an_empty_texture_says_until_when_it_waits() {
        let still = (id(), Size::new(4000, 3000));
        let mut pool = Pool::<u32>::default();
        let mut made = 0;
        let now = Instant::now();
        let _ = frame(&mut pool, &mut made, &[still], now);
        assert_eq!(pool.waits(), None, "it's drawn");
        let _ = frame(&mut pool, &mut made, &[], now);
        let due = now + KEPT_FOR;
        assert_eq!(pool.waits(), Some(due));
        let _ = frame(&mut pool, &mut made, &[], due);
        assert_eq!(pool.waits(), None);
        assert!(pool.waiting.is_empty() && pool.held.is_empty());
    }

    #[test]
    fn a_video_takes_turns_between_two_textures() {
        let size = Size::new(1920, 1080);
        let mut pool = Pool::<u32>::default();
        let mut made = 0;
        let mut now = Instant::now();
        let mut shown: Option<image::Id> = None;
        for _ in 0..100 {
            let texture = pool.take(size).unwrap_or_else(|| {
                made += 1;
                made
            });
            let next = id();
            pool.hold(next, size, texture, false);
            if let Some(last) = shown.replace(next) {
                assert!(pool.give_back(last, now, |_| {}));
            }
            pool.trim(now);
            now += Duration::from_millis(16);
        }
        assert_eq!(made, 2);
    }

    #[test]
    fn textures_no_picture_comes_for_go() {
        let mut pool = Pool::<u32>::default();
        let now = Instant::now();
        assert!(!pool.give_back(id(), now, |_| {}), "not one of its own");
        // Dragged larger, each frame of another size.
        for width in 1..50 {
            let picture = id();
            pool.hold(picture, Size::new(width, 9), width, false);
            assert!(pool.give_back(picture, now, |_| {}));
            pool.trim(now);
        }
        assert_eq!(pool.waiting.len(), 1);
        assert_eq!(pool.take(Size::new(1, 9)), None, "the oldest went");
        pool.trim(now + KEPT_FOR);
        assert!(pool.waiting.is_empty());
    }

    #[test]
    fn large_pictures_and_wide_ones_have_their_own() {
        assert!(apart(1920, 1080, 1920 * 1080 * 4));
        assert!(apart(atlas::DEFAULT_SIZE + 1, 8, 8 * 4));
        assert!(!apart(128, 128, 128 * 128 * 4));
    }
}
