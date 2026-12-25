use crate::core::Size;
use crate::core::image;
use crate::graphics;
use crate::image::atlas;

use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub type Image = graphics::image::Buffer;

/// BACKCORD port: how long after the last one the cache is looked through
/// again though no new picture came.
const SWEEP: Duration = Duration::from_secs(2);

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

    pub fn contains(&self, handle: &image::Handle) -> bool {
        self.map.contains_key(&handle.id())
    }

    /// Drops the pictures drawn no more: `on_drop` hears of each its
    /// shared page, if it's on one, its place and its bind group.
    ///
    /// BACKCORD port: at once when a new one came, as stock, and every
    /// [`SWEEP`] besides. Stock then dropped none, so what the picture viewer
    /// or the channel before had shown kept its textures until two more
    /// pictures came, however long that took.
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
