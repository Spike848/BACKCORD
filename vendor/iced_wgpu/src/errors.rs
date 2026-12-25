//! BACKCORD port: what the device reports goes to the app's log, not a
//! panic. Stock, wgpu panics on any error the renderer doesn't catch in an
//! error scope (a texture or buffer the GPU had no memory for, say), which
//! ends the app; logged, the frame it spoiled is dropped and the next one
//! is drawn; when wgpu can't go on without that memory, the device is taken
//! for lost. A device that's lost (the driver reset, was updated, or the
//! graphics card went) is logged too, and the app told: nothing is drawn
//! with it from then on, and the app makes its windows again on a new one.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static REPORT: OnceLock<fn(&str)> = OnceLock::new();
static COUNT: AtomicU32 = AtomicU32::new(0);
/// The errors that may have spoiled a frame: all but a device's loss.
static SPOILED: AtomicU32 = AtomicU32::new(0);
/// The windows' device is lost, and no new one is made yet.
static LOST: AtomicBool = AtomicBool::new(false);
static ON_LOST: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// The GPU had no memory for something the frame being drawn asked for.
static OUT_OF_MEMORY: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// This thread is inside [`guarded`].
    static GUARDED: Cell<bool> = const { Cell::new(false) };
    /// This thread is inside [`tried`], and whether the device reported an
    /// error meanwhile.
    static TRIED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// What to do when the windows' device is lost, on whichever thread finds
/// out. Every window has to close before a new one opens: iced keeps the
/// device while one is open.
pub fn on_device_lost(act: impl Fn() + Send + Sync + 'static) {
    let _ = ON_LOST.set(Box::new(act));
}

/// Whether the windows' device is lost, and nothing is drawn.
pub fn device_lost() -> bool {
    LOST.load(Ordering::Relaxed)
}

/// Takes the windows' device for lost, and tells the app, once.
fn lose() {
    if !LOST.swap(true, Ordering::Relaxed)
        && let Some(act) = ON_LOST.get()
    {
        act();
    }
}

/// As if the device was lost, for the test display.
pub fn pretend_device_lost() {
    report("the GPU device is taken for lost, as asked");
    lose();
}

/// The GPU had no memory left for a frame: the app makes its windows again,
/// which gives back all the memory they held.
pub(crate) fn lose_for_memory() {
    report("the GPU ran out of memory; its device is let go");
    lose();
}

/// Whether a panic on this thread, now, is only wgpu's at a device that's
/// lost or out of memory, which [`guarded`] ends. Asked by the app's panic
/// hook, which runs before the panic is caught.
pub fn panic_is_the_devices() -> bool {
    GUARDED.get() && (device_lost() || OUT_OF_MEMORY.load(Ordering::Relaxed))
}

/// Runs `ask`, which asks things of the windows' device. A device lost in
/// the middle of it, or out of memory, makes wgpu panic at whatever is asked
/// of it next; that isn't the app's end: none comes back, and the app hears
/// of the loss. Any other panic goes on.
pub(crate) fn guarded<T>(ask: impl FnOnce() -> T) -> Option<T> {
    OUT_OF_MEMORY.store(false, Ordering::Relaxed);
    GUARDED.set(true);
    let done = catch_unwind(AssertUnwindSafe(ask));
    GUARDED.set(false);
    match done {
        // Nothing panicked, but a texture there was no memory for is broken
        // for good, and so is every frame that uses it.
        Ok(_) if OUT_OF_MEMORY.load(Ordering::Relaxed) && !device_lost() => {
            lose_for_memory();
            None
        }
        Ok(done) => Some(done),
        Err(_) if device_lost() => None,
        Err(_) if OUT_OF_MEMORY.load(Ordering::Relaxed) => {
            lose_for_memory();
            None
        }
        Err(panic) => resume_unwind(panic),
    }
}

/// [`guarded`], for what's asked of the windows' device on a thread beside
/// a frame, whose own memory error stays the frame's to find.
pub(crate) fn beside<T>(ask: impl FnOnce() -> T) -> Option<T> {
    GUARDED.set(true);
    let done = catch_unwind(AssertUnwindSafe(ask));
    GUARDED.set(false);
    match done {
        Ok(done) => Some(done),
        Err(_)
            if device_lost() || OUT_OF_MEMORY.load(Ordering::Relaxed) =>
        {
            None
        }
        Err(panic) => resume_unwind(panic),
    }
}

/// [`beside`], for things that can be done without: none comes back when the
/// device reported an error at any of them, which spoils no frame, and one
/// for want of memory doesn't lose the device. wgpu reports an error on the
/// thread that made it.
pub(crate) fn tried<T>(make: impl FnOnce() -> T) -> Option<T> {
    TRIED.set(Some(false));
    let made = beside(make);
    let failed = TRIED.replace(None) == Some(true);
    made.filter(|_| !failed)
}

/// Notes that the windows draw with `device`, just made, and hears of its
/// loss.
pub(crate) fn watch_window(device: &wgpu::Device) {
    LOST.store(false, Ordering::Relaxed);
    watch_with(device, lose);
}

/// Where the device's errors go: the app's log.
pub fn set_error_report(report: fn(&str)) {
    let _ = REPORT.set(report);
}

/// How many errors there were, a device's loss apart: what an earlier frame uploaded may not be
/// there once this grows.
pub(crate) fn count() -> u32 {
    SPOILED.load(Ordering::Relaxed)
}

/// Whether the `count`th error (from 0) is told: the first ten, then one
/// in a thousand, so an error each frame doesn't fill the log.
fn told(count: u32) -> bool {
    count < 10 || count.is_multiple_of(1000)
}

fn report(message: &str) {
    if told(COUNT.fetch_add(1, Ordering::Relaxed)) {
        match REPORT.get() {
            Some(report) => report(message),
            None => log::error!("{message}"),
        }
    }
}

/// Sends `device`'s uncaught errors, and its loss, to the report.
pub(crate) fn watch(device: &wgpu::Device) {
    watch_with(device, || {});
}

fn watch_with(
    device: &wgpu::Device,
    lost: impl Fn() + Send + Sync + 'static,
) {
    device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| {
        if TRIED.get().is_some() {
            TRIED.set(Some(true));
            report(&format!("the GPU couldn't make something: {error}"));
            return;
        }
        let _ = SPOILED.fetch_add(1, Ordering::Relaxed);
        if matches!(error, wgpu::Error::OutOfMemory { .. }) {
            OUT_OF_MEMORY.store(true, Ordering::Relaxed);
        }
        report(&format!("the GPU reported an error: {error}"));
    }));
    device.set_device_lost_callback(move |reason, message| {
        report(&format!("the GPU device was lost ({reason:?}): {message}"));
        // Destroyed, the app let it go itself.
        if reason != wgpu::DeviceLostReason::Destroyed {
            lost();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, as what it sets is the whole process's.
    #[test]
    fn only_the_devices_own_panics_are_caught() {
        assert_eq!(guarded(|| 7), Some(7));
        assert!(!panic_is_the_devices());
        // A bug's panic goes on, and is told as one.
        let bug = catch_unwind(|| {
            guarded(|| {
                assert!(!panic_is_the_devices());
                panic!("a bug");
            })
        });
        assert!(bug.is_err());
        assert!(!device_lost());
        // Out of memory in the middle of a frame: the device is let go.
        let drawn = guarded(|| {
            OUT_OF_MEMORY.store(true, Ordering::Relaxed);
            assert!(panic_is_the_devices());
            panic!("no memory");
        });
        assert_eq!(drawn, None::<()>);
        assert!(device_lost());
        // Lost, a panic elsewhere is still a bug.
        assert!(!panic_is_the_devices());
        assert_eq!(guarded(|| panic!("lost")), None::<()>);
        LOST.store(false, Ordering::Relaxed);
        // Out of memory with no panic: let go of too.
        let drawn = guarded(|| OUT_OF_MEMORY.store(true, Ordering::Relaxed));
        assert_eq!(drawn, None::<()>);
        assert!(device_lost());
        LOST.store(false, Ordering::Relaxed);
    }

    #[test]
    fn an_error_each_frame_is_told_now_and_then() {
        let told: Vec<u32> =
            (0..3000).filter(|count| super::told(*count)).collect();
        assert_eq!(told, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 1000, 2000]);
    }
}
