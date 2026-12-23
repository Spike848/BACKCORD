//! Whether a broadcasting program (OBS, XSplit) runs here, for Streamer
//! Mode. The game scan already lists every process, so its answer is used
//! while it's fresh; with game detection off, the names alone are listed.

use std::{
    ffi::OsStr,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// How long the game scan's answer counts: a little past its own interval.
const FRESH: Duration = Duration::from_secs(20);

/// What the last game scan saw, and when.
static SEEN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// The programs, by their process's whole name: Linux cuts a name at 15
/// letters, and NixOS runs OBS as `.obs-wrapped`. XSplit's virtual camera
/// is another program, which films for calls.
fn is_broadcaster(name: &OsStr) -> bool {
    const NAMES: [&str; 6] = [
        "obs",
        "obs.exe",
        "obs32.exe",
        "obs64.exe",
        ".obs-wrapped",
        "xsplit.core.exe",
    ];
    NAMES.iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn any(system: &System) -> bool {
    system
        .processes()
        .values()
        .any(|process| is_broadcaster(process.name()))
}

/// Keeps what a game scan's list of processes says.
pub(super) fn note(system: &System) {
    *SEEN.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), any(system)));
}

/// An answer still fresh at `now`.
fn fresh(seen: Option<(Instant, bool)>, now: Instant) -> Option<bool> {
    seen.filter(|(at, _)| now.saturating_duration_since(*at) < FRESH)
        .map(|(_, running)| running)
}

/// Whether OBS or XSplit runs now. It may list the processes: call it off
/// the window's thread.
pub fn broadcasting() -> bool {
    let seen = *SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(running) = fresh(seen, Instant::now()) {
        return running;
    }
    if !sysinfo::IS_SUPPORTED_SYSTEM {
        return false;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    any(&system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_broadcasting_programs_count() {
        for name in [
            "obs",
            "obs64.exe",
            "OBS64.EXE",
            ".obs-wrapped",
            "XSplit.Core.exe",
        ] {
            assert!(is_broadcaster(OsStr::new(name)), "{name}");
        }
        for name in [
            "obsidian",
            "Obsidian.exe",
            "obs-cli",
            "XSplitVCam.exe",
            "robs",
            "",
        ] {
            assert!(!is_broadcaster(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn the_game_scans_answer_counts_until_it_is_old() {
        let then = Instant::now();
        assert_eq!(fresh(None, then), None);
        let next_scan = then + Duration::from_secs(15);
        assert_eq!(fresh(Some((then, true)), next_scan), Some(true));
        assert_eq!(fresh(Some((then, false)), then), Some(false));
        assert_eq!(fresh(Some((then, true)), then + FRESH), None);
    }
}
