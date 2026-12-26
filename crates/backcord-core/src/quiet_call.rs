//! Quiet Call (the "call_tools" plug-ins): while a call goes on with BACKCORD's
//! window minimized or in the tray, the window's thread, which only draws
//! and handles what nobody sees then, runs at Windows' EcoQoS (efficient
//! cores, a low clock), and the memory nobody uses goes back to the system.
//! The call's own threads (sound, network, the microphone) keep the full
//! speed `audio_io::FullSpeed` holds for them. [`Meter`] measures the
//! process's CPU time while quiet and while the window shows, so Settings
//! can show what it saves.
//!
//! A call in a helper process of its own would save more, but BACKCORD's
//! voice shares its gateway session, its DAVE keys and its devices with
//! the window's process; this is the closest measurable saving.

use std::time::{Duration, Instant};

/// The CPU time this process has had, all threads, user and system.
pub fn cpu_time() -> Option<Duration> {
    platform::cpu_time()
}

#[cfg(feature = "discord")]
pub use crate::audio_io::window_shown;

/// Puts the calling thread at EcoQoS, or gives it back to the system.
/// Called from the window's thread. Elsewhere than Windows nothing
/// changes: a thread's lowered priority can't be raised back without
/// privileges there.
pub fn quiet_this_thread(quiet: bool) {
    platform::quiet_this_thread(quiet);
}

/// Puts the calling thread a little above ordinary ones, as browsers do
/// with theirs that draws: called from the window's thread, so a busy
/// program in front doesn't keep it from scrolling. Elsewhere than Windows
/// nothing changes.
pub fn raise_window_thread() {
    platform::raise_this_thread();
}

/// What Quiet Call measured: the time and CPU time while quiet, and in a
/// call with the window showing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    quiet: bool,
    /// When and at what CPU time the last reading in a call was.
    mark: Option<(Instant, Duration)>,
    pub quiet_time: Duration,
    pub quiet_cpu: Duration,
    pub shown_time: Duration,
    pub shown_cpu: Duration,
    /// How many times it went quiet.
    pub times: u32,
}

impl Meter {
    /// Nothing measured yet.
    pub const fn new() -> Self {
        Self {
            quiet: false,
            mark: None,
            quiet_time: Duration::ZERO,
            quiet_cpu: Duration::ZERO,
            shown_time: Duration::ZERO,
            shown_cpu: Duration::ZERO,
            times: 0,
        }
    }

    /// Whether it's quiet now.
    pub fn quiet(&self) -> bool {
        self.quiet
    }

    /// Whether a call began or ended, or the window was hidden or came back
    /// in one, since the last reading: time for another ([`Self::note`]).
    /// Between those, one long stretch measures as well as many short ones.
    pub fn turned(&self, in_call: bool, hidden: bool) -> bool {
        self.mark.is_some() != in_call || self.quiet != (in_call && hidden)
    }

    /// A reading at `now`, at CPU time `cpu`: whether a call goes on and
    /// whether the window is hidden or minimized. The time since the last
    /// reading counts as it was then. Gives the new state when it changes.
    pub fn note(
        &mut self,
        in_call: bool,
        hidden: bool,
        now: Instant,
        cpu: Duration,
    ) -> Option<bool> {
        if let Some((then, cpu_then)) = self.mark {
            let time = now.saturating_duration_since(then);
            let used = cpu.saturating_sub(cpu_then);
            if self.quiet {
                self.quiet_time += time;
                self.quiet_cpu += used;
            } else {
                self.shown_time += time;
                self.shown_cpu += used;
            }
        }
        self.mark = in_call.then_some((now, cpu));
        let quiet = in_call && hidden;
        if quiet == self.quiet {
            return None;
        }
        self.quiet = quiet;
        if quiet {
            self.times += 1;
        }
        Some(quiet)
    }

    /// CPU used as a share of one core over `time`, in percent.
    pub fn share(cpu: Duration, time: Duration) -> Option<f64> {
        (time >= Duration::from_secs(1)).then(|| cpu.as_secs_f64() / time.as_secs_f64() * 100.0)
    }
}

#[cfg(windows)]
mod platform {
    use std::time::Duration;

    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{
            GetCurrentProcess, GetCurrentThread, GetProcessTimes, SetThreadInformation,
            SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        },
    };

    /// `ThreadPowerThrottling` and its state, as Windows 11's SDK has them.
    const THREAD_POWER_THROTTLING: i32 = 4;
    const EXECUTION_SPEED: u32 = 1;

    #[repr(C)]
    struct ThrottlingState {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }

    pub(super) fn cpu_time() -> Option<Duration> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: this process's pseudo handle and four times to fill.
        let read = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut ended,
                &mut kernel,
                &mut user,
            )
        };
        let ticks =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        // In 100 ns ticks.
        (read != 0).then(|| Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
    }

    pub(super) fn raise_this_thread() {
        // SAFETY: this thread's pseudo handle.
        let set = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
        if set == 0 {
            tracing::debug!("Windows kept the window's thread at its priority");
        }
    }

    pub(super) fn quiet_this_thread(quiet: bool) {
        let state = ThrottlingState {
            version: 1,
            // Quiet, execution speed is throttled; otherwise the system
            // decides, as it did before.
            control_mask: if quiet { EXECUTION_SPEED } else { 0 },
            state_mask: if quiet { EXECUTION_SPEED } else { 0 },
        };
        // SAFETY: this thread's pseudo handle and a state of the size given.
        let set = unsafe {
            SetThreadInformation(
                GetCurrentThread(),
                THREAD_POWER_THROTTLING,
                std::ptr::from_ref(&state).cast(),
                size_of::<ThrottlingState>() as u32,
            )
        };
        if set == 0 {
            tracing::debug!("Windows kept the window's thread as it was");
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::time::Duration;

    pub(super) fn cpu_time() -> Option<Duration> {
        // utime and stime, the 14th and 15th fields, after the name's ')'.
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks: u64 =
            fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        // SAFETY: a plain query.
        let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let per_second = u64::try_from(per_second).ok().filter(|hz| *hz > 0)?;
        Some(Duration::from_micros(ticks * 1_000_000 / per_second))
    }

    pub(super) fn raise_this_thread() {}

    pub(super) fn quiet_this_thread(_quiet: bool) {}
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use std::time::Duration;

    pub(super) fn cpu_time() -> Option<Duration> {
        None
    }

    pub(super) fn raise_this_thread() {}

    pub(super) fn quiet_this_thread(_quiet: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_the_quiet_and_the_shown_call_apart() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let cpu = Duration::from_millis;
        let mut meter = Meter::default();
        // No call: nothing counts, never quiet.
        assert!(!meter.turned(false, true));
        assert_eq!(meter.note(false, true, at(0), cpu(0)), None);
        // A call with the window showing, then minimized.
        assert!(meter.turned(true, false), "a call began");
        assert_eq!(meter.note(true, false, at(10), cpu(1_000)), None);
        assert!(!meter.turned(true, false), "it goes on");
        assert!(meter.turned(true, true), "minimized");
        assert_eq!(meter.note(true, true, at(20), cpu(3_000)), Some(true));
        assert!(meter.quiet());
        assert!(!meter.turned(true, true), "it stays so");
        assert!(meter.turned(true, false), "back");
        assert!(meter.turned(false, true), "the call ended");
        assert_eq!(meter.shown_time, Duration::from_secs(10));
        assert_eq!(meter.shown_cpu, cpu(2_000));
        assert_eq!(meter.note(true, true, at(30), cpu(3_500)), None);
        // The call ends while minimized: no longer quiet.
        assert_eq!(meter.note(false, true, at(40), cpu(3_600)), Some(false));
        assert_eq!(meter.quiet_time, Duration::from_secs(20));
        assert_eq!(meter.quiet_cpu, cpu(600));
        assert_eq!(meter.times, 1);
        assert_eq!(meter.note(false, true, at(50), cpu(9_000)), None);
        assert_eq!(meter.quiet_time, Duration::from_secs(20), "after the call");
        let share = Meter::share(meter.quiet_cpu, meter.quiet_time).unwrap();
        assert!((share - 3.0).abs() < 1e-9);
        assert_eq!(Meter::share(cpu(5), Duration::ZERO), None);
    }

    #[test]
    fn reads_this_process_cpu_time() {
        if cfg!(any(windows, target_os = "linux")) {
            let before = cpu_time().unwrap();
            let mut sum = 0u64;
            for index in 0..5_000_000u64 {
                sum = sum.wrapping_add(index.rotate_left(3));
            }
            std::hint::black_box(sum);
            assert!(cpu_time().unwrap() >= before);
        }
        quiet_this_thread(true);
        quiet_this_thread(false);
    }
}
