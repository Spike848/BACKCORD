//! Which renderer draws, chosen once as BACKCORD starts: the GPU setting,
//! unless `--renderer` says otherwise for this start. A GPU that fails to
//! start ends the window (`Exit::UseSoftware`); `main` starts BACKCORD again
//! on the CPU with the reason, and that start says so. The next one tries
//! the GPU again, as a driver being updated is back by then; failing twice
//! in a row turns the setting off. The window system allows one renderer per
//! process, so a changed setting applies from the next start (Settings'
//! Restart BACKCORD).

use std::path::Path;

use crate::layout::Prefs;

/// The renderer for this start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub gpu: bool,
    /// This start replaced one whose GPU failed: it tells of it.
    pub failed: bool,
}

/// What a start after a failed GPU says. The technical reason stays in the
/// log.
pub const NOTICE: &str = "GPU rendering failed to start, so BACKCORD is using software rendering.";

/// So many starts in a row whose GPU failed turn the setting off.
const FAILURES: u8 = 2;

/// The renderer `requested` (`--renderer`) or kept in `prefs`; after
/// a GPU failure (`failure`), the CPU, with the setting turned off if it's
/// the second in a row.
pub fn plan(root: &Path, prefs: &Prefs, requested: Option<bool>, failure: Option<String>) -> Plan {
    let saved = prefs.gpu_rendering.unwrap_or(true);
    iced_wgpu::LOW_POWER.store(low_power(prefs), std::sync::atomic::Ordering::Relaxed);
    let plan = choose(requested, saved, failure.is_some());
    if let Some(reason) = failure {
        tracing::warn!(%reason, "started on the CPU after the GPU failed");
        let failures = prefs.gpu_failures.unwrap_or(0).saturating_add(1);
        crate::layout::store(root, "gpu_failures", failures);
        if saved && failures >= FAILURES {
            crate::layout::store(root, "gpu_rendering", false);
        }
    }
    plan
}

/// Whether the windows draw on the integrated card where there are two: as
/// chosen in Settings, else on a laptop, whose fast card would stay awake,
/// and drain the battery, for a window of text. A desktop takes its fastest.
pub fn low_power(prefs: &Prefs) -> bool {
    prefs.gpu_low_power.unwrap_or_else(laptop)
}

/// Whether Windows takes this computer for a laptop or a tablet, by its
/// maker's word: a desktop on a UPS, which has a battery too, isn't one.
#[cfg(windows)]
fn laptop() -> bool {
    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn PowerDeterminePlatformRoleEx(version: u32) -> i32;
    }
    /// `POWER_PLATFORM_ROLE_V2`, which knows tablets.
    const VERSION: u32 = 2;
    // SAFETY: it takes a number and only reads what the firmware says.
    portable(unsafe { PowerDeterminePlatformRoleEx(VERSION) })
}

#[cfg(not(windows))]
fn laptop() -> bool {
    false
}

/// `PlatformRoleMobile` and `PlatformRoleSlate`.
#[cfg(any(windows, test))]
fn portable(role: i32) -> bool {
    matches!(role, 2 | 8)
}

/// The window opened. Drawn with the GPU, that works: the failures before
/// don't count.
pub fn worked(root: &Path, prefs: &mut Prefs) {
    if crate::renderer::gpu() && prefs.gpu_failures.take().is_some() {
        crate::layout::forget(root, "gpu_failures");
    }
}

fn choose(requested: Option<bool>, saved: bool, failed: bool) -> Plan {
    let gpu = requested.unwrap_or(saved) && !failed;
    // A failure always starts on the CPU.
    Plan { gpu, failed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Layout;

    /// The renderer of a start on `root` as its file is now.
    fn start(root: &Path, requested: Option<bool>, failure: Option<String>) -> Plan {
        plan(root, &Layout::read(root).prefs, requested, failure)
    }

    #[test]
    fn the_setting_chooses_unless_the_flag_does() {
        assert!(!choose(None, false, false).gpu);
        assert!(choose(None, true, false).gpu);
        assert!(!choose(Some(false), true, false).gpu);
        assert!(choose(Some(true), false, false).gpu);
    }

    #[test]
    fn only_a_laptop_takes_the_integrated_card_unasked() {
        // Desktop, workstation, server, unspecified.
        for role in [0, 1, 3, 4, 5, 7] {
            assert!(!portable(role), "role {role}");
        }
        assert!(portable(2) && portable(8));
        for chosen in [false, true] {
            let prefs = Prefs {
                gpu_low_power: Some(chosen),
                ..Prefs::default()
            };
            assert_eq!(low_power(&prefs), chosen);
        }
    }

    #[test]
    fn a_start_after_a_gpu_failure_draws_on_the_cpu_and_says_so() {
        let plan = choose(Some(false), true, true);
        assert_eq!(
            plan,
            Plan {
                gpu: false,
                failed: true
            }
        );
        assert!(!choose(None, false, false).failed);
    }

    #[test]
    fn the_second_failure_in_a_row_turns_the_setting_off() {
        let folder = tempfile::tempdir().expect("a folder");
        crate::layout::store(folder.path(), "gpu_rendering", true);
        crate::layout::flush(folder.path());
        assert!(start(folder.path(), None, None).gpu);
        let after = start(folder.path(), Some(false), Some("no adapter".into()));
        assert!(after.failed && !after.gpu);
        let kept = Layout::read(folder.path()).prefs;
        assert_eq!(kept.gpu_rendering, Some(true), "tried again");
        assert_eq!(kept.gpu_failures, Some(1));
        assert!(start(folder.path(), None, None).gpu);
        let again = start(folder.path(), None, Some("no adapter".into()));
        assert!(again.failed && !again.gpu);
        let kept = Layout::read(folder.path()).prefs;
        assert_eq!(kept.gpu_rendering, Some(false));
        assert!(!start(folder.path(), None, None).gpu);
    }
}
