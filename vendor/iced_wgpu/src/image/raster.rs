use crate::core::Size;
use crate::core::image;
use crate::graphics;
use crate::image::atlas;

use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

pub type Image = graphics::image::Buffer;

/// BACKCORD port: how long after the last one the cache is looked through
/// again though no new picture came.
const SWEEP: Duration = Duration::from_secs(2);

/// BACKCORD port: how the app reads the pictures it keeps packed in a
/// `Handle::Bytes`: their size, none for any other bytes, and their pixels,
/// straight RGBA.
struct Packed {
    size: fn(&[u8]) -> Option<Size<u32>>,
    pixels: fn(&[u8]) -> Option<Vec<u8>>,
}

static PACKED: OnceLock<Packed> = OnceLock::new();

/// BACKCORD port: has pictures read that the app keeps packed: a large one
/// drawn for long is on the card, and its pixels are only wanted when it's
/// uploaded again.
pub fn set_packed(
    size: fn(&[u8]) -> Option<Size<u32>>,
    pixels: fn(&[u8]) -> Option<Vec<u8>>,
) {
    let _ = PACKED.set(Packed { size, pixels });
}

/// BACKCORD port: the size of a picture kept packed; none for any other.
pub(super) fn packed_size(handle: &image::Handle) -> Option<Size<u32>> {
    let image::Handle::Bytes(_, bytes) = handle else {
        return None;
    };
    (PACKED.get()?.size)(bytes)
}

fn unpacked(handle: &image::Handle) -> Option<Image> {
    let image::Handle::Bytes(_, bytes) = handle else {
        return None;
    };
    let size = packed_size(handle)?;
    let pixels = (PACKED.get()?.pixels)(bytes)?;
    Image::from_raw(size.width, size.height, pixels.into())
}

/// Entry in cache corresponding to an image handle
#[derive(Debug)]
pub enum Memory {
    /// Image data on host
    Host(Image),
    /// Storage entry
    Device {
        entry: atlas::Entry,
        /// BACKCORD port: the shared page it's on; none on a texture of
        /// its own.
        page: Option<usize>,
        bind_group: Arc<wgpu::BindGroup>,
        allocation: Option<Weak<image::Memory>>,
    },
    Error(image::Error),
}

impl Memory {
    pub fn load(handle: &image::Handle) -> Self {
        if let Some(image) = unpacked(handle) {
            return Self::Host(image);
        }
        match graphics::image::load(handle) {
            Ok(image) => Self::Host(image),
            Err(error) => Self::Error(error),
        }
    }

    pub fn dimensions(&self) -> Size<u32> {
        match self {
            Memory::Host(image) => {
                let (width, height) = image.dimensions();

                Size::new(width, height)
            }
            Memory::Device { entry, .. } => entry.size(),
            Memory::Error(_) => Size::new(1, 1),
        }
    }

    pub fn host(&self) -> Option<Image> {
        match self {
            Memory::Host(image) => Some(image.clone()),
            Memory::Device { .. } | Memory::Error(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Cache {
    map: FxHashMap<image::Id, Memory>,
    hits: FxHashSet<image::Id>,
    should_trim: bool,
    /// BACKCORD port: when it was last looked through.
    trimmed: Option<Instant>,
}

impl Cache {
    pub fn get_mut(&mut self, handle: &image::Handle) -> Option<&mut Memory> {
        let _ = self.hits.insert(handle.id());

        self.map.get_mut(&handle.id())
    }

    pub fn insert(&mut self, handle: &image::Handle, memory: Memory) {
        let _ = self.map.insert(handle.id(), memory);
        let _ = self.hits.insert(handle.id());

        self.should_trim = true;
    }

    /// BACKCORD port: its texture is another picture's now.
    pub fn forget(&mut self, id: image::Id) {
        let _ = self.map.remove(&id);
    }

    /// BACKCORD port: the pictures on the shared page `from` leave it, each
    /// told to `on_drop`: the next frame that draws one uploads it again,
    /// from its handle's pixels.
    pub fn leave(&mut self, from: usize, mut on_drop: impl FnMut(&atlas::Entry)) {
        self.map.retain(|_, memory| {
            let Memory::Device {
                entry,
                page: Some(page),
                allocation,
                ..
            } = memory
            else {
                return true;
            };
            let held = allocation
                .as_ref()
                .is_some_and(|allocation| allocation.strong_count() > 0);
            if *page != from || held {
                return true;
            }
            on_drop(entry);
            false
        });
    }

    pub fn contains(&self, handle: &image::Handle) -> bool {
        self.map.contains_key(&handle.id())
    }

    /// Drops the pictures drawn no more: `on_drop` hears of each its
    /// shared page, if it's on one, its place and its bind group.
    ///
    /// BACKCORD port: those this frame didn't draw, at once when a new one
    /// came, and every [`SWEEP`] besides. Stock kept any drawn since it last
    /// looked, a moving picture's last frame until the one after the next, so
    /// each had three places on the card. And without a new one it dropped
    /// none, so what the picture viewer or the channel before had shown kept
    /// its textures until two more pictures came, however long that took.
    pub fn trim(
        &mut self,
        now: Instant,
        mut on_drop: impl FnMut(
            image::Id,
            Option<usize>,
            &atlas::Entry,
            &Arc<wgpu::BindGroup>,
        ),
    ) {
        let waited = self.trimmed.is_none_or(|trimmed| {
            now.saturating_duration_since(trimmed) >= SWEEP
        });
        if !self.should_trim && !waited {
            self.hits.clear();
            return;
        }
        self.trimmed = Some(now);

        let hits = &self.hits;

        self.map.retain(|id, memory| {
            // Retain active allocations
            if let Memory::Device { allocation, .. } = memory
                && allocation
                    .as_ref()
                    .is_some_and(|allocation| allocation.strong_count() > 0)
            {
                return true;
            }

            let retain = hits.contains(id);

            if !retain {
                log::debug!("Dropping image allocation: {id:?}");

                if let Memory::Device {
                    entry,
                    page,
                    bind_group,
                    ..
                } = memory
                {
                    on_drop(*id, *page, entry, bind_group);
                }
            }

            retain
        });

        self.hits.clear();
        self.should_trim = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture the app keeps packed says its size without being unpacked,
    /// and is ready in the frame that asks for it; other bytes are left to
    /// the worker.
    #[test]
    fn a_picture_kept_packed_is_read_as_the_app_says() {
        fn size(bytes: &[u8]) -> Option<Size<u32>> {
            (bytes.first() == Some(&b'p')).then(|| Size::new(2, 1))
        }
        set_packed(size, |bytes| Some(bytes[1..].repeat(8)));
        let packed = image::Handle::from_bytes(vec![b'p', 7]);
        assert_eq!(packed_size(&packed), Some(Size::new(2, 1)));
        let Memory::Host(read) = Memory::load(&packed) else {
            panic!("it's read");
        };
        assert_eq!(read.dimensions(), (2, 1));
        assert!(read.iter().all(|byte| *byte == 7));
        let other = image::Handle::from_bytes(vec![b'x', 7]);
        assert_eq!(packed_size(&other), None);
        let bare = image::Handle::from_rgba(1, 1, vec![0; 4]);
        assert_eq!(packed_size(&bare), None);
    }

    /// A moving picture's last frame goes in the very frame that draws the
    /// next, though it was drawn in several before.
    #[test]
    fn a_moving_picture_s_last_frame_goes_as_the_next_comes() {
        let picture = || image::Handle::from_rgba(1, 1, vec![0; 4]);
        let mut cache = Cache::default();
        let now = Instant::now();
        let (still, mut last) = (picture(), picture());
        for handle in [&still, &last] {
            cache.insert(handle, Memory::Error(image::Error::OutOfMemory));
        }
        cache.trim(now, |_, _, _, _| {});
        for _ in 0..5 {
            for _ in 0..3 {
                assert!(cache.get_mut(&still).is_some());
                assert!(cache.get_mut(&last).is_some());
                cache.trim(now, |_, _, _, _| {});
            }
            let next = picture();
            assert!(cache.get_mut(&still).is_some());
            cache.insert(&next, Memory::Error(image::Error::OutOfMemory));
            cache.trim(now, |_, _, _, _| {});
            assert!(!cache.contains(&last));
            assert!(cache.contains(&still));
            last = next;
        }
    }

    /// A picture closed over a still window goes, though no other comes;
    /// those still drawn stay.
    #[test]
    fn a_picture_drawn_no_more_goes_though_none_comes_after_it() {
        let picture = || image::Handle::from_rgba(1, 1, vec![0; 4]);
        let (shown, closed) = (picture(), picture());
        let mut cache = Cache::default();
        let start = Instant::now();
        for handle in [&shown, &closed] {
            cache.insert(handle, Memory::Error(image::Error::OutOfMemory));
        }
        cache.trim(start, |_, _, _, _| {});

        // Both are drawn for a while, then one alone.
        assert!(cache.get_mut(&closed).is_some());
        for frame in 1..=50 {
            assert!(cache.get_mut(&shown).is_some());
            cache.trim(start + SWEEP * frame / 10, |_, _, _, _| {});
            if frame < 10 {
                assert!(cache.contains(&closed), "too early");
            }
        }
        assert!(!cache.contains(&closed));
        assert!(cache.contains(&shown));
    }
}
