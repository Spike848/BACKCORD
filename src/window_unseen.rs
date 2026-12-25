//! Whether BACKCORD's window can be seen, as Windows says while it's neither
//! minimized nor in the tray: on a virtual desktop that isn't shown Windows
//! "cloaks" it, and behind the lock screen or with the display off nobody
//! sees any window. What moves in it asks for no frames meanwhile
//! (`Heard::Unseen`). Nothing is asked on a timer: Windows tells the window
//! that hears the session's end (`session_end.rs`), on its thread.
//!
//! Other apps' windows over it don't count: Windows doesn't say whether one
//! can be seen through.

use std::sync::{Mutex, MutexGuard, PoisonError};

use backcord_iced::{Heard, Tell};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::GetCurrentProcessId,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            WindowsAndMessaging::{
                DEVICE_NOTIFY_WINDOW_HANDLE, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED,
                OBJID_WINDOW, PBT_POWERSETTINGCHANGE, WINEVENT_OUTOFCONTEXT, WM_POWERBROADCAST,
                WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
            },
        },
    },
    core::GUID,
};

/// The display of this session going off, dimming or coming on
/// (`GUID_SESSION_DISPLAY_STATUS`).
const DISPLAY: GUID = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);
/// What it says of a display that's off.
const OFF: u8 = 0;

/// What a change of `DISPLAY` comes with (`POWERBROADCAST_SETTING`).
#[repr(C)]
struct PowerSetting {
    setting: GUID,
    length: u32,
    data: [u8; 1],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterPowerSettingNotification(
        recipient: HWND,
        setting: *const GUID,
        flags: u32,
    ) -> *mut std::ffi::c_void;
}

/// What hides the window, and what the window was last told.
#[derive(Default)]
struct Seen {
    cloaked: bool,
    locked: bool,
    off: bool,
    told: bool,
}

impl Seen {
    /// Whether it can't be seen, when that isn't what was last told.
    fn news(&mut self) -> Option<bool> {
        let unseen = self.cloaked || self.locked || self.off;
        (std::mem::replace(&mut self.told, unseen) != unseen).then_some(unseen)
    }
}

struct Watched {
    /// The main window's handle, 0 before there's one.
    window: isize,
    tell: Option<Tell>,
    seen: Seen,
}

static WATCHED: Mutex<Watched> = Mutex::new(Watched {
    window: 0,
    tell: None,
    seen: Seen {
        cloaked: false,
        locked: false,
        off: false,
        told: false,
    },
});

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes in a change, and tells the window when it can be seen again or no
/// longer.
fn change(with: impl FnOnce(&mut Watched)) {
    let mut watched = watched();
    with(&mut watched);
    if let Some(tell) = watched.tell.clone()
        && let Some(unseen) = watched.seen.news()
    {
        tell(Heard::Unseen(unseen));
    }
}

/// The main window was made: `tell` hears of it from now on. It takes
/// itself for seen until told.
pub fn attach(window: HWND, tell: Tell) {
    change(|watched| {
        watched.window = window as isize;
        watched.tell = Some(tell);
        watched.seen.cloaked = cloaked(window);
        watched.seen.told = false;
    });
}

/// Has Windows tell of the display to `listener` and of cloaked windows to
/// this thread, which runs its messages.
pub fn listen(listener: HWND) {
    // SAFETY: the listener is this thread's window and the setting a
    // constant; the hook's procedure is this module's, called as this thread
    // takes its messages. Both last as long as BACKCORD runs.
    let (display, hook) = unsafe {
        (
            RegisterPowerSettingNotification(listener, &DISPLAY, DEVICE_NOTIFY_WINDOW_HANDLE),
            SetWinEventHook(
                EVENT_OBJECT_CLOAKED,
                EVENT_OBJECT_UNCLOAKED,
                std::ptr::null_mut(),
                Some(cloaking),
                GetCurrentProcessId(),
                0,
                WINEVENT_OUTOFCONTEXT,
            ),
        )
    };
    if display.is_null() || hook.is_null() {
        tracing::warn!("Windows won't say when the window can't be seen");
    }
}

/// A message to the listener: Windows locked or unlocked, or the display
/// off or on.
pub fn heard(message: u32, wparam: WPARAM, lparam: LPARAM) {
    match (message, wparam as u32) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => change(|watched| watched.seen.locked = true),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => {
            change(|watched| watched.seen.locked = false);
        }
        (WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE) if lparam != 0 => {
            // SAFETY: with this message Windows passes a
            // `POWERBROADCAST_SETTING`, which lasts until it's answered.
            let setting = unsafe { &*(lparam as *const PowerSetting) };
            if setting.setting.data1 == DISPLAY.data1 && setting.length > 0 {
                let off = setting.data[0] == OFF;
                change(|watched| watched.seen.off = off);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn cloaking(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW {
        return;
    }
    change(|watched| {
        if watched.window == window as isize {
            watched.seen.cloaked = cloaked(window);
        }
    });
}

fn cloaked(window: HWND) -> bool {
    let mut why = 0_u32;
    // SAFETY: only writes the number passed, of the size said; a window gone
    // meanwhile is an error.
    let result = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&raw mut why).cast(),
            std::mem::size_of_val(&why) as u32,
        )
    };
    result == 0 && why != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_told_once_and_seen_only_with_nothing_hiding_it() {
        let mut seen = Seen::default();
        assert_eq!(seen.news(), None, "taken for seen");
        seen.locked = true;
        assert_eq!(seen.news(), Some(true));
        seen.off = true;
        assert_eq!(seen.news(), None);
        seen.locked = false;
        assert_eq!(seen.news(), None, "the display is still off");
        seen.off = false;
        assert_eq!(seen.news(), Some(false));
    }
}
