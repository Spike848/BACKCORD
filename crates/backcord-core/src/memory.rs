//! Trim Memory When Away, in Advanced: once nobody has used BACKCORD for a
//! while, the memory it holds without using goes back to the system. The
//! next use reads back what it needs, a little slower the first time.

/// Hands back what memory BACKCORD can: on Windows its working set, which
/// the system pages out as it needs; on Linux the allocator's free pages.
pub fn trim() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        // SAFETY: the current process's pseudo-handle needs no closing, and
        // the two sizes at usize::MAX ask Windows to empty the working set.
        let trimmed =
            unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
        if let Err(error) = trimmed {
            tracing::debug!(%error, "could not trim memory");
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: malloc_trim only hands back free pages; nothing in use moves.
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

/// Hands back, `delay` from now, the free pages Windows' heap keeps for
/// later: what reading Discord's READY, a channel's history and its pictures
/// freed as they came in. Nothing in use is paged out, so nothing reads
/// slower afterwards, unlike [`trim`]. Asked again meanwhile, it runs once.
/// On Linux the connection hands back glibc's free pages itself.
pub fn free_unused(delay: std::time::Duration) {
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WAITING: AtomicBool = AtomicBool::new(false);
        if WAITING.swap(true, Ordering::AcqRel) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("backcord-free-memory".to_owned())
            .spawn(move || {
                std::thread::sleep(delay);
                WAITING.store(false, Ordering::Release);
                optimize_heaps();
            });
        if spawned.is_err() {
            WAITING.store(false, Ordering::Release);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = delay;
    }
}

/// Has every heap of the process give back the memory it caches.
#[cfg(windows)]
fn optimize_heaps() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    /// `HEAP_OPTIMIZE_RESOURCES_INFORMATION`, at its version 1.
    #[repr(C)]
    struct Request {
        version: u32,
        flags: u32,
    }
    let request = Request {
        version: 1,
        flags: 0,
    };
    // SAFETY: no heap named means all of them; `request` is the struct this
    // class takes, of the size given, and lives through the call.
    let freed = unsafe {
        HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(std::ptr::from_ref(&request).cast()),
            size_of::<Request>(),
        )
    };
    if let Err(error) = freed {
        tracing::debug!(%error, "could not hand back the heap's free memory");
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Memory the heap still uses is as it was after its free pages went.
    #[test]
    fn handing_back_free_memory_leaves_what_is_in_use() {
        let kept: Vec<Vec<u8>> = (0..512).map(|at| vec![at as u8; 4096]).collect();
        drop((0..4096).map(|_| vec![1_u8; 4096]).collect::<Vec<_>>());
        super::optimize_heaps();
        assert!(
            kept.iter()
                .enumerate()
                .all(|(at, page)| page.iter().all(|byte| *byte == at as u8))
        );
    }
}
