//! BACKCORD port: the textures small pictures share. Stock kept them in one
//! texture of many layers, made again and copied whole for each layer more
//! or fewer: while pictures arrived, or moving ones came and went, frames
//! waited for that, several times in one of them. Here each page is a
//! texture of its own: one more is made beside the others, an empty one is
//! let go, and nothing drawn is ever copied or moved.

use super::allocator::{Allocator, Region};
use super::{Allocation, Atlas, DEFAULT_SIZE, Entry};
use crate::core::Size;

use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a page stays empty before it's let go. A moving picture's next
/// frame is uploaded before the last one leaves: with no wait, a page they
/// fill in turn would go and be made again about every frame.
const KEPT_FOR: Duration = Duration::from_secs(3);

/// How often a page with little left on it is looked for ([`Shelf::sparse`]).
const LOOK: Duration = Duration::from_secs(10);

/// The pixels of a page.
const AREA: u32 = DEFAULT_SIZE * DEFAULT_SIZE;

const PAGE: Size<u32> = Size {
    width: DEFAULT_SIZE,
    height: DEFAULT_SIZE,
};

/// Where a picture is: its page, its part of it, and what draws from it.
#[derive(Debug)]
pub struct Place {
    pub page: usize,
    pub entry: Entry,
    pub bind_group: Arc<wgpu::BindGroup>,
}

pub struct Pages {
    backend: wgpu::Backend,
    layout: wgpu::BindGroupLayout,
    shelf: Shelf<Atlas>,
}

impl Pages {
    pub fn new(backend: wgpu::Backend, layout: wgpu::BindGroupLayout) -> Self {
        Self {
            backend,
            layout,
            shelf: Shelf::default(),
        }
    }

    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        belt: &mut crate::belt::StagingBelt,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Option<Place> {
        let (backend, layout) = (self.backend, &self.layout);

        // Larger than a page: a texture of its own, whole where the device
        // makes one so large, else in pieces.
        if width > PAGE.width || height > PAGE.height {
            let most = device.limits().max_texture_dimension_2d;
            let mut texture = if width.max(height) <= most {
                Atlas::exactly(device, backend, layout.clone(), width, height)
            } else {
                Atlas::new(device, backend, layout.clone())
            };
            let entry =
                texture.upload(device, encoder, belt, width, height, pixels)?;
            let bind_group = texture.bind_group().clone();

            return Some(Place {
                page: self.shelf.put_apart(texture),
                entry,
                bind_group,
            });
        }

        let (page, region) = self.shelf.place(width, height, || {
            Atlas::exactly(
                device,
                backend,
                layout.clone(),
                PAGE.width,
                PAGE.height,
            )
        })?;
        let texture = self.shelf.texture(page)?;
        let allocation = Allocation::Partial {
            layer: 0,
            region,
            atlas_size: PAGE,
        };
        texture.upload_allocation(
            pixels,
            width,
            0,
            &allocation,
            device,
            encoder,
            belt,
        );

        Some(Place {
            page,
            bind_group: texture.bind_group().clone(),
            entry: Entry::Contiguous(allocation),
        })
    }

    /// The picture at `entry` of `page` is drawn no more.
    pub fn remove(&mut self, page: usize, entry: &Entry, now: Instant) {
        let region = match entry {
            Entry::Contiguous(Allocation::Partial { region, .. }) => {
                Some(region)
            }
            Entry::Contiguous(Allocation::Full { .. })
            | Entry::Fragmented { .. } => None,
        };
        self.shelf.remove(page, region, now);
    }

    /// Lets go of the pages that stayed empty, but one while the others
    /// have little room.
    pub fn trim(&mut self, now: Instant) {
        self.shelf.trim(now);
    }

    /// When the last trim's empty pages go, if a frame ends by then; none
    /// when all that's left stays.
    pub fn waits(&self) -> Option<Instant> {
        self.shelf.waits
    }

    /// A page to empty, now and then: see [`Shelf::sparse`].
    #[cfg(feature = "image")]
    pub fn sparse(&mut self, now: Instant) -> Option<usize> {
        self.shelf.sparse(now)
    }
}

struct Page<T> {
    texture: T,
    /// What's free of it; none for one picture's own.
    allocator: Option<Allocator>,
    /// Since when it holds nothing.
    empty_since: Option<Instant>,
    /// It's being emptied: pictures go on the others while they have room,
    /// also once it's empty and waits to go.
    closing: bool,
}

/// The pages, each at the same index while it's there.
struct Shelf<T> {
    pages: Vec<Option<Page<T>>>,
    /// When a page to empty was last looked for.
    looked: Option<Instant>,
    /// See [`Pages::waits`].
    waits: Option<Instant>,
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            looked: None,
            waits: None,
        }
    }
}

impl<T> Shelf<T> {
    /// Room for a picture no larger than a page, on the first page that has
    /// it, or on a new one that `make` makes.
    fn place(
        &mut self,
        width: u32,
        height: u32,
        make: impl FnOnce() -> T,
    ) -> Option<(usize, Region)> {
        for closing in [false, true] {
            for (at, page) in self.pages.iter_mut().enumerate() {
                if let Some(page) = page
                    && page.closing == closing
                    && let Some(allocator) = &mut page.allocator
                    && let Some(region) = allocator.allocate(width, height)
                {
                    page.empty_since = None;
                    page.closing = false;
                    return Some((at, region));
                }
            }
        }

        let mut allocator = Allocator::new(PAGE);
        let region = allocator.allocate(width, height)?;
        let at = self.put(Page {
            texture: make(),
            allocator: Some(allocator),
            empty_since: None,
            closing: false,
        });
        Some((at, region))
    }

    /// Keeps `texture`, one picture's own.
    fn put_apart(&mut self, texture: T) -> usize {
        self.put(Page {
            texture,
            allocator: None,
            empty_since: None,
            closing: false,
        })
    }

    fn put(&mut self, page: Page<T>) -> usize {
        if let Some(at) = self.pages.iter().position(Option::is_none) {
            self.pages[at] = Some(page);
            return at;
        }
        self.pages.push(Some(page));
        self.pages.len() - 1
    }

    fn texture(&self, page: usize) -> Option<&T> {
        self.pages.get(page)?.as_ref().map(|page| &page.texture)
    }

    /// Frees `region` of `page`; one picture's own page goes at once.
    fn remove(&mut self, page: usize, region: Option<&Region>, now: Instant) {
        let Some(slot) = self.pages.get_mut(page) else {
            return;
        };
        match (slot.as_mut(), region) {
            (
                Some(Page {
                    allocator: Some(allocator),
                    empty_since,
                    ..
                }),
                Some(region),
            ) => {
                allocator.deallocate(region);
                if allocator.is_empty() {
                    // Whole again, whatever pieces it was cut into.
                    *allocator = Allocator::new(PAGE);
                    *empty_since = Some(now);
                }
            }
            _ => *slot = None,
        }
    }

    /// The page with the fewest pixels taken, when that's less than a
    /// quarter and the others have four times as many free: a channel full
    /// of pictures leaves a few avatars on each of the pages it filled, and
    /// each kept its 4 MiB. Its pictures, a quarter of a page at the most,
    /// are uploaded again on the others. Looked for every [`LOOK`].
    #[cfg(feature = "image")]
    fn sparse(&mut self, now: Instant) -> Option<usize> {
        let looked = *self.looked.get_or_insert(now);
        if now.saturating_duration_since(looked) < LOOK {
            return None;
        }
        self.looked = Some(now);

        let taken = |page: &Option<Page<T>>| {
            let allocator = page.as_ref()?.allocator.as_ref()?;
            (!allocator.is_empty()).then(|| allocator.used())
        };
        let (at, used) = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(at, page)| Some((at, taken(page)?)))
            .min_by_key(|(_, used)| *used)?;
        let room: u32 = self
            .pages
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != at)
            .filter_map(|(_, page)| Some(AREA.saturating_sub(taken(page)?)))
            .sum();
        if used > AREA / 4 || room < used * 4 {
            return None;
        }
        self.pages[at].as_mut()?.closing = true;
        Some(at)
    }

    fn trim(&mut self, now: Instant) {
        // An empty page waits for the next picture only while those with
        // pictures have less than a quarter free.
        let mut spare = self.pages.iter().flatten().any(|page| {
            page.allocator.as_ref().is_some_and(|allocator| {
                !allocator.is_empty() && allocator.used() < AREA / 4 * 3
            })
        });
        self.waits = None;
        for slot in &mut self.pages {
            let Some(since) = slot.as_ref().and_then(|page| page.empty_since)
            else {
                continue;
            };
            // The first stays, for the next picture, unless there's room.
            if spare {
                if now.saturating_duration_since(since) >= KEPT_FOR {
                    *slot = None;
                } else {
                    self.waits = self.waits.max(Some(since + KEPT_FOR));
                }
            }
            spare = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// Places a picture, counting the textures made.
    fn put(
        shelf: &mut Shelf<u32>,
        made: &mut u32,
        side: u32,
    ) -> (usize, Region) {
        shelf
            .place(side, side, || {
                *made += 1;
                *made
            })
            .expect("room")
    }

    fn there(shelf: &Shelf<u32>) -> usize {
        shelf.pages.iter().flatten().count()
    }

    /// Sixty moving pictures, a new frame of each every time: a few
    /// textures, where 120 pictures fit, serve a thousand frames.
    #[test]
    fn moving_pictures_make_only_a_few_textures() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let mut now = Instant::now();
        let mut shown: Vec<(usize, Region)> = Vec::new();
        for _ in 0..1000 {
            let next: Vec<_> =
                (0..60).map(|_| put(&mut shelf, &mut made, 128)).collect();
            for (page, region) in std::mem::replace(&mut shown, next) {
                shelf.remove(page, Some(&region), now);
            }
            shelf.trim(now);
            now += FRAME;
        }
        assert!(made <= 8, "{made} textures");
    }

    /// Pictures that arrive while others are drawn leave those where they
    /// are, on the texture they were on.
    #[test]
    fn a_new_page_moves_no_picture() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let (page, region) = put(&mut shelf, &mut made, 500);
        let at = region.position();
        for _ in 0..40 {
            let _ = put(&mut shelf, &mut made, 500);
        }
        assert!(made > 1);
        assert_eq!(shelf.texture(page), Some(&1));
        assert_eq!(region.position(), at);
    }

    #[test]
    fn empty_pages_go_after_a_while_but_one() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let start = Instant::now();
        // One fills a page.
        let held: Vec<_> =
            (0..4).map(|_| put(&mut shelf, &mut made, 1000)).collect();
        assert_eq!(there(&shelf), 4);
        for (page, region) in &held[..3] {
            shelf.remove(*page, Some(region), start);
        }
        shelf.trim(start + KEPT_FOR / 2);
        assert_eq!(there(&shelf), 4, "too early");
        assert_eq!(shelf.waits, Some(start + KEPT_FOR));
        shelf.trim(start + KEPT_FOR);
        assert_eq!(there(&shelf), 2, "the picture's and a spare");
        assert_eq!(shelf.waits, None, "the spare waits for no frame");
        assert_eq!(shelf.texture(held[3].0), Some(&4), "still at its index");
        let _ = put(&mut shelf, &mut made, 1000);
        assert_eq!(made, 4, "the spare was taken");
    }

    /// With room beside a picture, no empty page is kept for the next.
    #[test]
    fn no_empty_page_waits_while_another_has_room() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let start = Instant::now();
        let (full, region) = put(&mut shelf, &mut made, 1000);
        let _ = put(&mut shelf, &mut made, 64);
        shelf.remove(full, Some(&region), start);
        shelf.trim(start + KEPT_FOR / 2);
        assert_eq!(there(&shelf), 2, "too early");
        shelf.trim(start + KEPT_FOR);
        assert_eq!(there(&shelf), 1);
    }

    /// An avatar left on a page of its own moves to one with room, though
    /// its page comes first, and the page goes.
    #[cfg(feature = "image")]
    #[test]
    fn a_page_with_little_left_is_emptied() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let start = Instant::now();
        let (first, avatar) = put(&mut shelf, &mut made, 40);
        let (_, large) = put(&mut shelf, &mut made, 900);
        let (second, _still) = put(&mut shelf, &mut made, 600);
        assert_ne!(first, second);
        shelf.remove(first, Some(&large), start);
        assert_eq!(shelf.sparse(start), None, "not looked for yet");
        let now = start + LOOK;
        assert_eq!(shelf.sparse(now), Some(first));
        shelf.remove(first, Some(&avatar), now);
        assert_eq!(put(&mut shelf, &mut made, 40).0, second);
        shelf.trim(now + KEPT_FOR);
        assert_eq!(there(&shelf), 1);
        assert_eq!(shelf.sparse(now + LOOK), None, "the last one stays");
        assert_eq!(made, 2);
    }

    /// Pages well filled stay as they are.
    #[cfg(feature = "image")]
    #[test]
    fn a_page_the_others_have_no_room_for_stays() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let start = Instant::now();
        let _full = put(&mut shelf, &mut made, 1000);
        let _some = put(&mut shelf, &mut made, 400);
        assert_eq!(shelf.sparse(start), None);
        assert_eq!(shelf.sparse(start + LOOK), None);
    }

    #[test]
    fn a_picture_s_own_page_goes_with_it_and_its_index_is_taken_again() {
        let mut shelf = Shelf::default();
        let mut made = 0;
        let own = shelf.put_apart(9);
        let (page, _region) = put(&mut shelf, &mut made, 64);
        assert_ne!(page, own, "nothing else goes on it");
        shelf.remove(own, None, Instant::now());
        assert_eq!(there(&shelf), 1);
        assert_eq!(shelf.put_apart(10), own);
    }
}
