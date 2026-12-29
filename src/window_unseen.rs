//! Whether BACKCORD's window can be seen, as Windows says while it's neither
//! minimized nor in the tray: on a virtual desktop that isn't shown Windows
//! "cloaks" it, and behind the lock screen or with the display off nobody
//! sees any window. What moves in it asks for no frames meanwhile
//! (`Heard::Unseen`). Windows tells the window that hears the session's end
//! (`session_end.rs`), on its thread. While the window is taken for unseen,
//! and only then, that thread also asks Windows every second whether it still
//! is: a change that was never told would leave a window in view all but still.
//!
//! Other apps' windows over it don't count: Windows doesn't say whether one
//! can be seen through.

use std::sync::{
    Mutex, MutexGuard, PoisonError,
    atomic::{AtomicIsize, Ordering},
};

use backcord_iced::{Heard, Tell};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            RemoteDesktop::{
                WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
                WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
                WTSSessionInfoEx,
            },
            Threading::GetCurrentProcessId,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            WindowsAndMessaging::{
                DEVICE_NOTIFY_WINDOW_HANDLE, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED,
                IsWindow, KillTimer, OBJID_WINDOW, PBT_POWERSETTINGCHANGE, PostMessageW, SetTimer,
                WINEVENT_OUTOFCONTEXT, WM_APP, WM_POWERBROADCAST, WM_TIMER, WM_WTSSESSION_CHANGE,
                WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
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

/// Has the listener ask Windows from now on (`session_end.rs` has `WM_APP` + 1).
const ASK: u32 = WM_APP + 2;
/// The listener's timer while the window is taken for unseen.
const ASKING: usize = 1;
/// How often it asks, in milliseconds.
const ASK_EVERY: u32 = 1000;
/// The listener's handle, 0 before there's one.
static LISTENER: AtomicIsize = AtomicIsize::new(0);
/// What Windows gave for telling it of the display, 0 for nothing.
static DISPLAY_TOLD: AtomicIsize = AtomicIsize::new(0);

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
    fn UnregisterPowerSettingNotification(told: *mut std::ffi::c_void) -> windows_sys::core::BOOL;
}

/// What hides the window, and what the window was last told.
#[derive(Default)]
struct Seen {
    cloaked: bool,
    locked: bool,
    off: bool,
    told: bool,
    /// Whether the window was last told that Windows is locked.
    lock_told: bool,
}

impl Seen {
    /// Whether Windows is locked, when that isn't what was last told.
    fn lock_news(&mut self) -> Option<bool> {
        let before = std::mem::replace(&mut self.lock_told, self.locked);
        (before != self.locked).then_some(self.locked)
    }

    /// Whether it can't be seen, when that isn't what was last told.
    fn news(&mut self) -> Option<bool> {
        let unseen = self.cloaked || self.locked || self.off;
        (std::mem::replace(&mut self.told, unseen) != unseen).then_some(unseen)
    }

    /// Takes in what Windows answered; whether it's `locked` it may not say.
    fn answered(&mut self, cloaked: bool, locked: Option<bool>) {
        self.cloaked = cloaked;
        self.locked = locked.unwrap_or(self.locked);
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
        lock_told: false,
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
        && let Some(locked) = watched.seen.lock_news()
    {
        tell(Heard::Locked(locked));
    }
    if let Some(tell) = watched.tell.clone()
        && let Some(unseen) = watched.seen.news()
    {
        tell(Heard::Unseen(unseen));
        let listener = LISTENER.load(Ordering::Relaxed);
        if unseen && listener != 0 {
            // SAFETY: the message carries no pointers; only the listener's
            // thread sets its timers.
            unsafe { PostMessageW(listener as HWND, ASK, 0, 0) };
        }
    }
}

/// Asks Windows whether what hides the window still does, and stops asking
/// once nothing does or the window is gone. On the listener's thread.
fn ask(listener: HWND) {
    let (window, told, off) = {
        let watched = watched();
        (watched.window as HWND, watched.seen.told, watched.seen.off)
    };
    // SAFETY: the timer is the listener's own, and a handle of a window gone
    // is only looked up.
    unsafe {
        if !told || IsWindow(window) == 0 {
            KillTimer(listener, ASKING);
            return;
        }
    }
    let (cloaked, locked) = (cloaked(window), locked());
    change(|watched| {
        if watched.window == window as isize {
            watched.seen.answered(cloaked, locked);
        }
    });
    if off {
        // Windows says how the display is only as it's asked to tell of it.
        hear_display(listener);
    }
}

/// Whether Windows is locked, if it says.
fn locked() -> Option<bool> {
    let mut answer = std::ptr::null_mut();
    let mut length = 0;
    // SAFETY: Windows writes where its answer is and how long, which is read
    // only when it's as long as the structure asked for, then freed.
    unsafe {
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut answer,
            &mut length,
        ) == 0
            || answer.is_null()
        {
            return None;
        }
        let state = (length as usize >= std::mem::size_of::<WTSINFOEXW>()).then(|| {
            let info = answer.cast::<WTSINFOEXW>().read_unaligned();
            (info.Level == 1).then_some(info.Data.WTSInfoExLevel1.SessionFlags as u32)
        });
        WTSFreeMemory(answer.cast());
        match state.flatten() {
            Some(WTS_SESSIONSTATE_LOCK) => Some(true),
            Some(WTS_SESSIONSTATE_UNLOCK) => Some(false),
            _ => None,
        }
    }
}

/// Has Windows tell `listener` of the display: how it is at once, then as it
/// changes. Whether it will.
fn hear_display(listener: HWND) -> bool {
    // SAFETY: the listener is this thread's window, which lasts as long as
    // BACKCORD runs, and the setting a constant; what's given back is what
    // Windows gave the last time, once.
    let told = unsafe {
        let before = DISPLAY_TOLD.swap(0, Ordering::Relaxed);
        if before != 0 {
            UnregisterPowerSettingNotification(before as *mut std::ffi::c_void);
        }
        RegisterPowerSettingNotification(listener, &DISPLAY, DEVICE_NOTIFY_WINDOW_HANDLE)
    };
    DISPLAY_TOLD.store(told as isize, Ordering::Relaxed);
    !told.is_null()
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
    LISTENER.store(listener as isize, Ordering::Relaxed);
    let display = hear_display(listener);
    // SAFETY: the hook's procedure is this module's, called as this thread
    // takes its messages, and lasts as long as BACKCORD runs.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            std::ptr::null_mut(),
            Some(cloaking),
            GetCurrentProcessId(),
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if !display || hook.is_null() {
        tracing::warn!("Windows won't say when the window can't be seen");
    }
    // The window may have been told it's unseen before there was a listener.
    // SAFETY: the message carries no pointers.
    unsafe { PostMessageW(listener, ASK, 0, 0) };
}

/// A message to the listener: Windows locked or unlocked, the display off or
/// on, or time to ask whether they still are.
pub fn heard(message: u32, wparam: WPARAM, lparam: LPARAM) {
    let listener = LISTENER.load(Ordering::Relaxed) as HWND;
    match (message, wparam as u32) {
        (ASK, _) => {
            // SAFETY: the listener is this thread's window; without a
            // procedure the timer only sends it `WM_TIMER`.
            unsafe { SetTimer(listener, ASKING, ASK_EVERY, None) };
        }
        (WM_TIMER, _) if wparam == ASKING => ask(listener),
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

    #[test]
    fn a_lock_is_told_once_and_apart_from_what_else_hides_the_window() {
        let mut seen = Seen {
            cloaked: true,
            ..Seen::default()
        };
        assert_eq!(seen.lock_news(), None);
        seen.locked = true;
        assert_eq!((seen.lock_news(), seen.lock_news()), (Some(true), None));
        // An unlock Windows never told of is found by asking.
        seen.answered(true, Some(false));
        assert_eq!(seen.lock_news(), Some(false));
    }

    #[test]
    fn asking_heals_a_change_never_told() {
        let mut seen = Seen::default();
        seen.answered(true, Some(true));
        assert_eq!(seen.news(), Some(true));
        seen.answered(false, None);
        assert_eq!(seen.news(), None, "still locked as far as it's known");
        seen.answered(false, Some(false));
        assert_eq!(seen.news(), Some(false));
    }
}
