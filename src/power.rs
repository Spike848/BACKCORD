//! Whether this computer runs on its battery, or Windows' Energy saver is on,
//! for Battery mode (`backcord_iced`'s `pictures::battery_mode`). Windows
//! tells the window that hears the session's end (`session_end.rs`) of each
//! change, on its thread; nothing looks at it in between, and the window
//! hears only of a change, so a desktop that's plugged in is told nothing.

use std::sync::atomic::{AtomicBool, Ordering};

use backcord_iced::{Heard, Tell};
use windows_sys::{
    Win32::{
        Foundation::{HWND, WPARAM},
        UI::WindowsAndMessaging::{
            DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE,
            WM_POWERBROADCAST,
        },
    },
    core::{BOOL, GUID},
};

/// Energy saver going on or off (`GUID_POWER_SAVING_STATUS`).
const SAVER: GUID = GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);

/// `SYSTEM_POWER_STATUS`.
#[repr(C)]
#[derive(Default)]
struct Status {
    /// 0 on the battery, 1 plugged in, 255 when Windows doesn't know.
    plugged: u8,
    _battery: u8,
    _percent: u8,
    /// 1 while Energy saver is on.
    saving: u8,
    _left: u32,
    _full: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemPowerStatus(status: *mut Status) -> BOOL;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterPowerSettingNotification(
        recipient: HWND,
        setting: *const GUID,
        flags: u32,
    ) -> *mut std::ffi::c_void;
}

impl Status {
    fn spares(&self) -> bool {
        self.plugged == 0 || self.saving == 1
    }
}

/// What the window was last told.
static TOLD: AtomicBool = AtomicBool::new(false);

/// Tells the window when it isn't as it was last told.
pub fn look(tell: &Tell) {
    let mut status = Status::default();
    // SAFETY: it only writes the status passed, laid out as Windows' own.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return;
    }
    let spares = status.spares();
    if TOLD.swap(spares, Ordering::Relaxed) != spares {
        tell(Heard::OnBattery(spares));
    }
}

/// Has Windows tell `listener` of Energy saver too; of the battery it tells
/// every window by itself.
pub fn listen(listener: HWND) {
    // SAFETY: the window is this thread's and lasts as long as BACKCORD runs,
    // and the setting's name is a constant.
    let told =
        unsafe { RegisterPowerSettingNotification(listener, &SAVER, DEVICE_NOTIFY_WINDOW_HANDLE) };
    if told.is_null() {
        tracing::debug!("Windows won't say when Energy saver goes on");
    }
}

/// Whether a message to the listener says that any of it may have changed.
pub fn changed(message: u32, wparam: WPARAM) -> bool {
    message == WM_POWERBROADCAST
        && matches!(
            wparam as u32,
            PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_is_spared_unplugged_or_with_energy_saver() {
        let status = |plugged, saving| Status {
            plugged,
            saving,
            ..Status::default()
        };
        assert!(status(0, 0).spares());
        assert!(status(1, 1).spares());
        assert!(!status(1, 0).spares(), "plugged in");
        assert!(!status(255, 0).spares(), "Windows doesn't know");
        assert_eq!(std::mem::size_of::<Status>(), 12, "as Windows lays it out");
    }
}
