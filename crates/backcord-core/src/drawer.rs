//! The window's thread keeps the small blocks it frees, for its next ones.
//!
//! Each time the window's view is built, thousands of small blocks are asked
//! of Windows' heap and those of the view before are freed, much the same
//! sizes over and over. Here they go in a drawer instead, by size, and come
//! out of it: a few instructions each, no lock. It holds [`MOST`] bytes at
//! the very most, so BACKCORD's memory stays as it was, unlike with an
//! allocator that has a heap of its own. Every other thread, and every larger
//! block, goes straight to the system.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::{Cell, UnsafeCell},
    sync::atomic::{AtomicBool, Ordering},
};

/// Sizes go up by this much, as the system's heap rounds them itself.
const STEP: usize = 16;
/// The largest block kept.
const LARGEST: usize = 1024;
const SIZES: usize = LARGEST / STEP;
/// The most blocks kept of one size.
const EACH: usize = 2048;
/// The most bytes kept in all.
const MOST: usize = 2 << 20;

/// BACKCORD's allocator on Windows: the system's, with the drawer before it.
pub struct Drawer;

struct Kept {
    /// How many are kept of each size, and which.
    count: [usize; SIZES],
    blocks: [[*mut u8; EACH]; SIZES],
    bytes: usize,
}

struct Shared(UnsafeCell<Kept>);

// SAFETY: only the one thread whose `MINE` is set touches what's inside, and
// `here` sets it for one thread ever.
unsafe impl Sync for Shared {}

static KEPT: Shared = Shared(UnsafeCell::new(Kept {
    count: [0; SIZES],
    blocks: [[std::ptr::null_mut(); EACH]; SIZES],
    bytes: 0,
}));
static TAKEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Whether the drawer is this thread's. It has no destructor, so it can
    /// be read whenever a block is asked for or freed.
    static MINE: Cell<bool> = const { Cell::new(false) };
}

/// Gives the drawer to the thread that calls first, for as long as BACKCORD
/// runs: the window's.
pub fn here() {
    if !TAKEN.swap(true, Ordering::AcqRel) {
        MINE.set(true);
    }
}

/// Which size a block of `layout` is kept as, if it's one the drawer keeps.
/// Whether its thread has the drawer or not, a block is made as large as its
/// size's largest, as another thread may free it.
fn size_of(layout: Layout) -> Option<usize> {
    (layout.size() <= LARGEST && layout.align() <= STEP && layout.size() > 0)
        .then(|| (layout.size() - 1) / STEP)
}

/// The layout every block of the size `size` is asked of the system with.
fn whole(size: usize) -> Layout {
    // SAFETY: the alignment is a power of two, and the size at most LARGEST.
    unsafe { Layout::from_size_align_unchecked((size + 1) * STEP, STEP) }
}

/// A block of that size out of the drawer, if this thread has it and it
/// holds one.
fn take(size: usize) -> Option<*mut u8> {
    if !MINE.get() {
        return None;
    }
    // SAFETY: the drawer is this thread's alone, and nothing below asks for
    // memory or keeps the reference.
    let kept = unsafe { &mut *KEPT.0.get() };
    let left = kept.count[size].checked_sub(1)?;
    kept.count[size] = left;
    kept.bytes -= (size + 1) * STEP;
    Some(kept.blocks[size][left])
}

/// Puts a block of that size in the drawer: false when this thread hasn't
/// got it, or it's full.
fn put(size: usize, block: *mut u8) -> bool {
    if !MINE.get() {
        return false;
    }
    // SAFETY: as in `take`.
    let kept = unsafe { &mut *KEPT.0.get() };
    let (count, bytes) = (kept.count[size], (size + 1) * STEP);
    if count == EACH || kept.bytes + bytes > MOST {
        return false;
    }
    kept.blocks[size][count] = block;
    kept.count[size] = count + 1;
    kept.bytes += bytes;
    true
}

// SAFETY: every block is the system's, asked for with `whole` of its size
// when it's one the drawer keeps and with its own layout when not, and given
// back with the same. One in the drawer was freed and is handed out once.
unsafe impl GlobalAlloc for Drawer {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match size_of(layout) {
            // SAFETY: `whole` is never empty.
            Some(size) => take(size).unwrap_or_else(|| unsafe { System.alloc(whole(size)) }),
            // SAFETY: the caller's own promise.
            None => unsafe { System.alloc(layout) },
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let Some(size) = size_of(layout) else {
            // SAFETY: the caller's own promise.
            return unsafe { System.alloc_zeroed(layout) };
        };
        match take(size) {
            Some(block) => {
                // SAFETY: the block has at least the layout's size.
                unsafe { block.write_bytes(0, layout.size()) };
                block
            }
            // SAFETY: `whole` is never empty.
            None => unsafe { System.alloc_zeroed(whole(size)) },
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        match size_of(layout) {
            Some(size) if put(size, block) => {}
            // SAFETY: the block was asked for with this very layout.
            Some(size) => unsafe { System.dealloc(block, whole(size)) },
            // SAFETY: as above.
            None => unsafe { System.dealloc(block, layout) },
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller promises the new size fits the alignment.
        let next = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        match (size_of(layout), size_of(next)) {
            (Some(from), Some(to)) if from == to => block,
            // SAFETY: the block was asked for with this very layout.
            (None, None) => unsafe { System.realloc(block, layout, new_size) },
            _ => {
                // SAFETY: both blocks hold the smaller of the two sizes, and
                // a new one overlaps none.
                unsafe {
                    let new = self.alloc(next);
                    if !new.is_null() {
                        new.copy_from_nonoverlapping(block, layout.size().min(new_size));
                        self.dealloc(block, layout);
                    }
                    new
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(size: usize) -> Layout {
        Layout::from_size_align(size, 8).unwrap()
    }

    /// One test, as one thread ever has the drawer.
    #[test]
    fn a_freed_block_comes_back_and_no_more_than_the_most_are_kept() {
        // SAFETY: every block is freed once, with the layout it has then.
        std::thread::spawn(|| unsafe {
            let drawer = Drawer;
            here();
            let first = drawer.alloc(of(40));
            first.write_bytes(7, 40);
            // Grown within its size, it stays where it is.
            assert_eq!(drawer.realloc(first, of(40), 48), first);
            drawer.dealloc(first, of(48));
            assert_ne!(drawer.alloc(of(49)), first, "another size");
            let again = drawer.alloc_zeroed(of(33));
            assert_eq!(again, first, "the same block, come back");
            assert!(
                std::slice::from_raw_parts(again, 33)
                    .iter()
                    .all(|b| *b == 0)
            );
            // Out of the drawer's sizes and back, with what it holds.
            again.write_bytes(9, 33);
            let large = drawer.realloc(again, of(33), 5000);
            let small = drawer.realloc(large, of(5000), 20);
            assert!(
                std::slice::from_raw_parts(small, 20)
                    .iter()
                    .all(|b| *b == 9)
            );
            // Another thread's block, freed here, and the other way round.
            let theirs = std::thread::spawn(|| Drawer.alloc(of(20)) as usize);
            let theirs = theirs.join().unwrap() as *mut u8;
            drawer.dealloc(theirs, of(20));
            assert_eq!(drawer.alloc(of(30)), theirs);
            let ours = theirs as usize;
            let freed = std::thread::spawn(move || Drawer.dealloc(ours as *mut u8, of(30)));
            freed.join().unwrap();
            // However many are freed.
            let kept = || (*KEPT.0.get()).bytes;
            for size in [16, 1024] {
                let many: Vec<_> = (0..5000).map(|_| drawer.alloc(of(size))).collect();
                for block in many {
                    drawer.dealloc(block, of(size));
                }
                assert!(kept() <= MOST, "{} kept", kept());
            }
            assert!(kept() > MOST / 2);
        })
        .join()
        .unwrap();
    }
}
