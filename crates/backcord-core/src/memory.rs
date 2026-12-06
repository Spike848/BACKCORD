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
