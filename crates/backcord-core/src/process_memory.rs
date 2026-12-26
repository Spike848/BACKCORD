//! What the system says BACKCORD's memory is: for DevTools' memory table and
//! the log's `memory:` lines, beside what its parts say they hold
//! (`held.rs`). On Windows the process's heap, the memory the graphics
//! driver has written straight to (write-combined), the threads' stacks and
//! the rest that's private; elsewhere what's resident alone.

use crate::held::Row;

const AREA: &str = "Process";

/// The rows, once `named` bytes of the heap have a holder's name. It goes
/// through the whole address space: not for the window's thread.
pub fn rows(named: u64) -> Vec<Row> {
    let mut rows = Vec::new();
    #[cfg(windows)]
    if let Some(reading) = read() {
        let sum = |name, bytes| Row::sum(AREA, name, bytes);
        rows.extend([
            sum("Private memory", reading.private),
            sum("Heap, in use", reading.heap_used).part(),
            sum(
                "Heap, in use by nothing listed here",
                reading.heap_used.saturating_sub(named),
            )
            .part(),
            sum(
                "Heap, free but not given back",
                reading.heap_held.saturating_sub(reading.heap_used),
            )
            .part(),
            Row::new(
                AREA,
                "Graphics, write-combined",
                reading.write_combined,
                reading.write_combined_blocks,
            )
            .part(),
            Row::new(AREA, "Threads' stacks", reading.stacks, reading.threads).part(),
            sum("Private, of drivers and others", reading.rest()).part(),
            sum("Program, fonts and models in it", reading.program).part(),
            sum("Files mapped", reading.mapped).part(),
        ]);
    }
    #[cfg(not(windows))]
    let _ = named;
    if let Some(reading) = crate::memory_ceiling::read() {
        rows.push(Row::sum(AREA, "Working set", reading.now).part());
    }
    rows
}

/// One look at the process, in bytes.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Default)]
struct Reading {
    /// What Task Manager's Commit size says.
    private: u64,
    /// The process heap, where Rust's and C's allocations are: what's in
    /// use, and what it holds of the system with what's free.
    heap_used: u64,
    heap_held: u64,
    write_combined: u64,
    write_combined_blocks: usize,
    stacks: u64,
    threads: usize,
    /// The program's and its libraries' files, and other files, mapped: the
    /// system drops and reads those again as it needs.
    program: u64,
    mapped: u64,
}

#[cfg(windows)]
impl Reading {
    /// The private memory that's none of the parts.
    fn rest(&self) -> u64 {
        self.private
            .saturating_sub(self.heap_held)
            .saturating_sub(self.write_combined)
            .saturating_sub(self.stacks)
    }
}

/// The pages allocated together, while they're gone through.
#[cfg(windows)]
#[derive(Default)]
struct Block {
    base: usize,
    private: u64,
    write_combined: u64,
    /// It has a page that guards a stack's end.
    guarded: bool,
}

#[cfg(windows)]
impl Block {
    fn count(&self, reading: &mut Reading) {
        if self.guarded {
            reading.stacks += self.private;
            reading.threads += 1;
        } else if self.write_combined > 0 {
            reading.write_combined += self.write_combined;
            reading.write_combined_blocks += 1;
        }
    }
}

#[cfg(windows)]
fn read() -> Option<Reading> {
    use windows::Win32::System::{
        Memory::{
            GetProcessHeap, HEAP_SUMMARY, HeapSummary, MEM_COMMIT, MEM_IMAGE, MEM_MAPPED,
            MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_WRITECOMBINE, VirtualQuery,
        },
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    };

    let mut reading = Reading::default();
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: the current process's pseudo handle, and the longer of the two
    // structs the function fills, with its own size.
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    }
    .ok()?;
    reading.private = counters.PrivateUsage as u64;

    let mut summary = HEAP_SUMMARY {
        cb: size_of::<HEAP_SUMMARY>() as u32,
        ..Default::default()
    };
    // The process's own heap alone: another could be destroyed as it's read.
    // HeapSummary takes well under a millisecond, where HeapWalk holds up
    // every thread that allocates while it goes through the blocks.
    // SAFETY: the process heap lasts as long as the process, no flag leaves
    // its lock out, and the struct says its size.
    let told = unsafe {
        GetProcessHeap().is_ok_and(|heap| HeapSummary(heap, 0, &raw mut summary).as_bool())
    };
    if told {
        reading.heap_used = summary.cbAllocated as u64;
        reading.heap_held = summary.cbCommitted as u64;
    }

    let mut at = 0usize;
    let mut block = Block::default();
    loop {
        let mut pages = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: only asks about the address, whatever is there, and the
        // struct is as long as it says.
        let told = unsafe {
            VirtualQuery(
                Some(std::ptr::without_provenance(at)),
                &raw mut pages,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if told == 0 {
            break;
        }
        if pages.State == MEM_COMMIT {
            let bytes = pages.RegionSize as u64;
            if pages.Type == MEM_PRIVATE {
                let base = pages.AllocationBase as usize;
                if base != block.base {
                    std::mem::take(&mut block).count(&mut reading);
                    block.base = base;
                }
                block.private += bytes;
                if pages.Protect.0 & PAGE_WRITECOMBINE.0 != 0 {
                    block.write_combined += bytes;
                }
                block.guarded |= pages.Protect.0 & PAGE_GUARD.0 != 0;
            } else if pages.Type == MEM_IMAGE {
                reading.program += bytes;
            } else if pages.Type == MEM_MAPPED {
                reading.mapped += bytes;
            }
        }
        let next = (pages.BaseAddress as usize).saturating_add(pages.RegionSize);
        if next <= at {
            break;
        }
        at = next;
    }
    block.count(&mut reading);
    Some(reading)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const LARGE: usize = 128 << 20;

    #[test]
    fn a_large_buffer_is_in_the_heap_and_the_parts_fit_in_the_whole() {
        let mut large: Vec<u8> = Vec::with_capacity(LARGE);
        large.push(1);
        let reading = read().expect("the process's memory");
        assert!(reading.heap_used >= LARGE as u64, "{reading:?}");
        assert!(reading.heap_held >= reading.heap_used, "{reading:?}");
        assert!(reading.private >= reading.heap_used, "{reading:?}");
        assert!(reading.stacks > 0 && reading.threads > 0, "{reading:?}");
        assert!(reading.program > 0, "{reading:?}");
        drop(large);
    }

    #[test]
    fn what_the_holders_name_leaves_the_heaps_unnamed_part() {
        let unnamed = |named| {
            rows(named)
                .into_iter()
                .find(|row| row.name == "Heap, in use by nothing listed here")
                .and_then(|row| row.bytes)
        };
        assert!(unnamed(0) > Some(0));
        assert_eq!(unnamed(u64::MAX), Some(0));
    }
}
