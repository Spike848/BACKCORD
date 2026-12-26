//! Memory Ceiling (Settings → Plugins) and `--peak-mb`: what BACKCORD's
//! memory is now and was at most, and on Windows a hard ceiling on its
//! working set, past which the system pages the rest out.

use std::sync::atomic::{AtomicU64, Ordering};

/// One reading, in bytes: the working set (resident memory) now, and the
/// most it has been since BACKCORD started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub now: u64,
    pub peak: u64,
}

const MB: u64 = 1024 * 1024;

/// What `--peak-mb` asked for this run, in MB; 0 for nothing.
static CLI_CEILING: AtomicU64 = AtomicU64::new(0);

/// Keeps the ceiling `--peak-mb` gave, for this run only.
pub fn set_cli_ceiling(mb: u64) {
    CLI_CEILING.store(mb, Ordering::Relaxed);
}

/// The ceiling `--peak-mb` gave, in MB.
pub fn cli_ceiling() -> Option<u64> {
    Some(CLI_CEILING.load(Ordering::Relaxed)).filter(|mb| *mb > 0)
}

/// Whole megabytes, rounded up.
pub fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(MB)
}

/// After the window closes: an error when `--peak-mb` was given and the
/// peak went past it.
pub fn verify_cli_peak() -> Result<(), String> {
    let Some(ceiling) = cli_ceiling() else {
        return Ok(());
    };
    let Some(reading) = read() else {
        return Ok(());
    };
    let peak = megabytes(reading.peak);
    if peak > ceiling {
        return Err(format!(
            "peak memory {peak} MB went over --peak-mb {ceiling}"
        ));
    }
    tracing::info!(peak, ceiling, "peak memory stayed under --peak-mb");
    Ok(())
}

/// This process's memory now.
#[cfg(windows)]
pub fn read() -> Option<Reading> {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: the current process's pseudo handle, and a counters struct of
    // the size it says.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) }.ok()?;
    Some(Reading {
        now: counters.WorkingSetSize as u64,
        peak: counters.PeakWorkingSetSize as u64,
    })
}

/// This process's memory now: `VmRSS` and `VmHWM` of /proc/self/status.
#[cfg(not(windows))]
pub fn read() -> Option<Reading> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |name: &str| -> Option<u64> {
        let line = status.lines().find(|line| line.starts_with(name))?;
        let kilobytes: u64 = line[name.len()..]
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()?;
        Some(kilobytes * 1024)
    };
    Some(Reading {
        now: field("VmRSS:")?,
        peak: field("VmHWM:")?,
    })
}

/// Sets, or with `None` lifts, a hard ceiling on the working set: past
/// it Windows pages memory out rather than letting it grow.
#[cfg(windows)]
pub fn hard_ceiling(bytes: Option<u64>) -> Result<(), String> {
    use windows::Win32::System::{
        Memory::{
            GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_DISABLE,
            QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE,
            SetProcessWorkingSetSizeEx,
        },
        Threading::GetCurrentProcess,
    };
    // SAFETY: the current process's pseudo handle needs no closing.
    let process = unsafe { GetCurrentProcess() };
    match bytes {
        Some(bytes) => {
            let maximum = usize::try_from(bytes.max(16 * MB)).unwrap_or(usize::MAX);
            let minimum = (maximum / 8).min(usize::try_from(8 * MB).unwrap_or(usize::MAX));
            // SAFETY: sizes only; the flags are Windows' own.
            unsafe {
                SetProcessWorkingSetSizeEx(
                    process,
                    minimum,
                    maximum,
                    QUOTA_LIMITS_HARDWS_MAX_ENABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
                )
            }
            .map_err(|error| error.to_string())
        }
        None => {
            let (mut minimum, mut maximum, mut flags) = (0usize, 0usize, 0u32);
            // SAFETY: three values to fill.
            let read = unsafe {
                GetProcessWorkingSetSizeEx(process, &mut minimum, &mut maximum, &mut flags)
            };
            if !read.as_bool() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            // SAFETY: the sizes Windows gave back, with the ceiling lifted.
            unsafe {
                SetProcessWorkingSetSizeEx(
                    process,
                    minimum,
                    maximum,
                    QUOTA_LIMITS_HARDWS_MAX_DISABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
                )
            }
            .map_err(|error| error.to_string())
        }
    }
}

/// Only Windows has a hard ceiling on a process's working set.
#[cfg(not(windows))]
pub fn hard_ceiling(bytes: Option<u64>) -> Result<(), String> {
    match bytes {
        Some(_) => Err("a hard ceiling works only on Windows".to_owned()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_reads_and_its_peak_is_at_least_now() {
        let reading = read().expect("a reading");
        assert!(reading.now > 0);
        assert!(reading.peak >= reading.now);
        assert_eq!(megabytes(1), 1);
        assert_eq!(megabytes(MB), 1);
        assert_eq!(megabytes(MB + 1), 2);
    }

    #[test]
    fn peak_mb_is_checked_only_when_given() {
        assert_eq!(cli_ceiling(), None);
        assert!(verify_cli_peak().is_ok());
        set_cli_ceiling(1);
        assert_eq!(cli_ceiling(), Some(1));
        assert!(verify_cli_peak().is_err(), "a test process is over 1 MB");
        set_cli_ceiling(u64::MAX / MB);
        assert!(verify_cli_peak().is_ok());
        set_cli_ceiling(0);
    }
}
