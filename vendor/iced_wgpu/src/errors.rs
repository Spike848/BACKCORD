//! BACKCORD port: what the device reports goes to the app's log, not a
//! panic. Stock, wgpu panics on any error the renderer doesn't catch in an
//! error scope (a texture or buffer the GPU had no memory for, say), which
//! ends the app; logged, the frame it spoiled is dropped and the next one
//! is drawn. A device that's lost is logged too.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

static REPORT: OnceLock<fn(&str)> = OnceLock::new();
static COUNT: AtomicU32 = AtomicU32::new(0);

/// Where the device's errors go: the app's log.
pub fn set_error_report(report: fn(&str)) {
    let _ = REPORT.set(report);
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
    device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| {
        report(&format!("the GPU reported an error: {error}"));
    }));
    device.set_device_lost_callback(|reason, message| {
        report(&format!("the GPU device was lost ({reason:?}): {message}"));
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_error_each_frame_is_told_now_and_then() {
        let told: Vec<u32> =
            (0..3000).filter(|count| super::told(*count)).collect();
        assert_eq!(told, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 1000, 2000]);
    }
}
