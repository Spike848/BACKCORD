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
/// slower afterwards, unlike [`trim`]. Asked again meanwhile, it runs once,
/// at the soonest of the times. From the first time on, it also runs by
/// itself: every [`OFTEN`] while that hands something back, down to every
/// [`SELDOM`] while it doesn't. The segment heap alone keeps the pages of
/// nearly every small block freed, and about 50 MB of larger ones'; scrolling,
/// calls and moving pictures free that much without any channel closing.
/// On Linux the connection hands back glibc's free pages itself.
pub fn free_unused(delay: std::time::Duration) {
    #[cfg(test)]
    ASKED.with(|asked| asked.set(asked.get() + 1));
    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static RUNNING: AtomicBool = AtomicBool::new(false);
        DUE.at(std::time::Instant::now() + delay);
        if RUNNING.swap(true, Ordering::AcqRel) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("backcord-free-memory".to_owned())
            .spawn(give_back_for_good);
        if spawned.is_err() {
            RUNNING.store(false, Ordering::Release);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = delay;
    }
}

#[cfg(test)]
thread_local! {
    /// How many times [`free_unused`] was asked for on this thread, for the
    /// tests.
    pub(crate) static ASKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// How long after the free pages went back they do again, while there were
/// any. Handing back 100 MB takes about 10 ms, on a thread of its own; the
/// others' allocations wait well under a millisecond meanwhile.
#[cfg(any(windows, test))]
const OFTEN: std::time::Duration = std::time::Duration::from_secs(30);
/// The longest between two times, once nothing came of the last ones: at
/// rest a thread wakes this seldom.
#[cfg(any(windows, test))]
const SELDOM: std::time::Duration = std::time::Duration::from_secs(120);
/// Less than this handed back counts as nothing.
#[cfg(any(windows, test))]
const WORTH_IT: usize = 1 << 20;

/// When [`free_unused`] was asked to run, and what wakes its thread.
#[cfg(any(windows, test))]
struct Due {
    asked: std::sync::Mutex<Option<std::time::Instant>>,
    again: std::sync::Condvar,
}

#[cfg(windows)]
static DUE: Due = Due::new();

#[cfg(any(windows, test))]
impl Due {
    const fn new() -> Self {
        Self {
            asked: std::sync::Mutex::new(None),
            again: std::sync::Condvar::new(),
        }
    }

    fn asked(&self) -> std::sync::MutexGuard<'_, Option<std::time::Instant>> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Asks for a run at `at`, or sooner if one was asked for.
    fn at(&self, at: std::time::Instant) {
        let mut asked = self.asked();
        *asked = Some(sooner(*asked, at));
        drop(asked);
        self.again.notify_one();
    }

    /// Waits for `rest`, or until the time asked for, which is then met.
    fn wait(&self, rest: std::time::Duration) {
        let rested = std::time::Instant::now() + rest;
        let mut asked = self.asked();
        loop {
            let now = std::time::Instant::now();
            let left = sooner(*asked, rested).saturating_duration_since(now);
            if left.is_zero() {
                if asked.is_some_and(|at| at <= now) {
                    *asked = None;
                }
                return;
            }
            asked = self
                .again
                .wait_timeout(asked, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

/// The sooner of when it was asked for, if it was, and `at`.
#[cfg(any(windows, test))]
fn sooner(asked: Option<std::time::Instant>, at: std::time::Instant) -> std::time::Instant {
    asked.map_or(at, |asked| asked.min(at))
}

/// How long to rest after a time that handed `back` bytes back, when the
/// rest before it was `rested`.
#[cfg(any(windows, test))]
fn next_rest(rested: std::time::Duration, back: usize) -> std::time::Duration {
    if back >= WORTH_IT {
        OFTEN
    } else {
        (rested * 2).min(SELDOM)
    }
}

/// Hands the free pages back whenever it's asked to, and by itself.
#[cfg(windows)]
fn give_back_for_good() {
    // The first time is the one asked for.
    let mut rest = SELDOM;
    loop {
        DUE.wait(rest);
        let before = committed();
        optimize_heaps();
        rest = next_rest(rest, before.saturating_sub(committed()));
    }
}

/// The process's private memory, in bytes; 0 if Windows doesn't say.
#[cfg(windows)]
fn committed() -> usize {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: the current process's pseudo-handle, and a counters struct of
    // the size it says.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) }
        .map_or(0, |()| counters.PagefileUsage)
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Due, OFTEN, SELDOM, WORTH_IT, next_rest, sooner};

    /// Free pages went back only as a channel closed, a call ended or the
    /// window was minimized: hours in one channel or a call kept them all.
    #[test]
    fn free_memory_goes_back_again_and_seldom_at_rest() {
        assert_eq!(next_rest(SELDOM, WORTH_IT), OFTEN, "it freed again");
        assert_eq!(next_rest(OFTEN, 0), OFTEN * 2);
        let mut rest = OFTEN;
        for _ in 0..10 {
            rest = next_rest(rest, WORTH_IT - 1);
        }
        assert_eq!(rest, SELDOM, "never longer");
    }

    /// Minimizing asks for a few seconds from now, though a channel closed
    /// just before asked for later.
    #[test]
    fn the_soonest_time_asked_for_counts() {
        let now = Instant::now();
        let later = now + Duration::from_secs(30);
        assert_eq!(sooner(None, later), later);
        assert_eq!(sooner(Some(later), now), now);
        assert_eq!(sooner(Some(now), later), now);
    }

    /// A long rest ends when it's asked for meanwhile, once; a rest that
    /// ends before the time asked for leaves it asked.
    #[test]
    fn a_rest_ends_when_asked_for() {
        let due = Due::new();
        let started = Instant::now();
        std::thread::scope(|threads| {
            threads.spawn(|| due.wait(Duration::from_secs(60)));
            due.at(Instant::now() + Duration::from_millis(20));
        });
        assert!(started.elapsed() < Duration::from_secs(30));
        assert_eq!(*due.asked(), None);
        due.at(Instant::now() + Duration::from_secs(60));
        due.wait(Duration::ZERO);
        assert!(due.asked().is_some());
    }

    /// Memory the heap still uses is as it was after its free pages went.
    #[cfg(windows)]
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
