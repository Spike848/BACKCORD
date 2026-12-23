//! BACKCORD port: what the renderer's buffers and textures take on the GPU,
//! by name, for the app's performance readout. Direct3D 12 alone tells
//! (wgpu's allocator report). It's read in the frame after it was asked
//! for, so nobody asking costs a check of one flag a frame.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static WANTED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// The names listed, those that take most.
const LISTED: usize = 6;

/// What the renderer held on the GPU when last read, and has the next frame
/// read it again: none until one did, or where the GPU's system doesn't tell.
pub fn gpu_memory() -> Option<String> {
    WANTED.store(true, Ordering::Relaxed);
    LAST.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Reads it, if it was asked for since the last time.
pub(crate) fn read(device: &wgpu::Device) {
    if !WANTED.swap(false, Ordering::Relaxed) {
        return;
    }
    let said = device.generate_allocator_report().map(|report| {
        said(
            report.total_reserved_bytes,
            report.total_allocated_bytes,
            report
                .allocations
                .iter()
                .map(|one| (one.name.as_str(), one.size)),
        )
    });
    *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = said;
}

fn said<'a>(
    held: u64,
    used: u64,
    allocations: impl Iterator<Item = (&'a str, u64)>,
) -> String {
    let megabytes = |bytes: u64| bytes as f64 / 1_048_576.0;
    let mut names: BTreeMap<&str, (u32, u64)> = BTreeMap::new();
    for (name, size) in allocations {
        let name = if name.is_empty() { "unnamed" } else { name };
        let (count, total) = names.entry(name).or_default();
        *count += 1;
        *total += size;
    }
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort_by_key(|(_, (_, total))| std::cmp::Reverse(*total));
    let listed: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|(name, (count, total))| {
            format!("{name} {count}x {:.1} MB", megabytes(*total))
        })
        .collect();
    format!(
        "{:.1} MB held, {:.1} MB used: {}",
        megabytes(held),
        megabytes(used),
        listed.join(", ")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_largest_come_first_and_the_same_name_counts_together() {
        let megabyte = 1 << 20;
        let all = [("belt", megabyte), ("atlas", 3 * megabyte), ("belt", megabyte)];
        assert_eq!(
            super::said(8 * megabyte, 5 * megabyte, all.into_iter()),
            "8.0 MB held, 5.0 MB used: atlas 1x 3.0 MB, belt 2x 2.0 MB"
        );
    }
}
