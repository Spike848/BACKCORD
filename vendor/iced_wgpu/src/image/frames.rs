//! BACKCORD port: a large picture's own texture, kept for the next one of
//! its size. A video is a new picture every frame: in the shared atlas, each
//! took a layer (cut into pieces past its size), and a stream made it grow
//! and copy itself. Here two textures of the video's exact size take turns:
//! the one the last frame leaves is written over by the next.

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
        let mut texture = self.pool.take(size).unwrap_or_else(|| {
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
        self.pool.hold(id, size, texture);

        Some((entry, bind_group))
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
}

struct Waiting<T> {
    size: Size<u32>,
    texture: T,
    since: Instant,
}

/// The textures pictures are in, and those waiting for one, oldest first.
struct Pool<T> {
    held: FxHashMap<image::Id, (Size<u32>, T)>,
    waiting: Vec<Waiting<T>>,
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Self {
            held: FxHashMap::default(),
            waiting: Vec::new(),
        }
    }
}

impl<T> Pool<T> {
    fn take(&mut self, size: Size<u32>) -> Option<T> {
        let at = self.waiting.iter().position(|free| free.size == size)?;
        Some(self.waiting.remove(at).texture)
    }

    fn hold(&mut self, id: image::Id, size: Size<u32>, texture: T) {
        let _ = self.held.insert(id, (size, texture));
    }

    fn give_back(
        &mut self,
        id: image::Id,
        now: Instant,
        empty: impl FnOnce(&mut T),
    ) -> bool {
        let Some((size, mut texture)) = self.held.remove(&id) else {
            return false;
        };
        empty(&mut texture);
        self.waiting.push(Waiting {
            size,
            texture,
            since: now,
        });
        true
    }

    /// No more wait than there are pictures drawn, each video leaving one a
    /// frame: a window dragged larger makes frames of a new size each time.
    fn trim(&mut self, now: Instant) {
        self.waiting
            .retain(|free| now.duration_since(free.since) < KEPT_FOR);
        let over = self.waiting.len().saturating_sub(self.held.len().max(1));
        drop(self.waiting.drain(..over));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> image::Id {
        image::Handle::from_rgba(1, 1, vec![0; 4]).id()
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
            pool.hold(next, size, texture);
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
            pool.hold(picture, Size::new(width, 9), width);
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
