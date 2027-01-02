//! The game overlay's window on Windows: kept above the others, games in a
//! window or borderless full screen too, out of Alt+Tab, never activated
//! by a click, on the monitor of the app in front. Windows lets a topmost
//! window fall under another topmost one, as a game in front may be, so
//! it's raised again every second and as soon as another app comes to the
//! front (`EVENT_SYSTEM_FOREGROUND`). A game in exclusive full screen
//! hides every window; Windows says when one is
//! (`QUNS_RUNNING_D3D_FULL_SCREEN`), and Settings then say to run it
//! borderless, as Discord does for its own overlay out of the game.
//!
//! winit gives the window `WS_EX_LAYERED | WS_EX_TRANSPARENT` while the
//! pointer goes through it; its own styles are added back whenever winit
//! sets the window's styles again. What's behind it is kept see-through the
//! same way, every second.

use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow},
        Gdi::{
            CreateRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST,
            MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
        },
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Shell::{
            DefSubclassProc, QUNS_RUNNING_D3D_FULL_SCREEN, RemoveWindowSubclass,
            SHQueryUserNotificationState, SetWindowSubclass,
        },
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GetClassNameW, GetShellWindow, GetWindowLongPtrW,
            GetWindowRect, HWND_TOPMOST, IsIconic, KillTimer, MA_NOACTIVATE, STYLESTRUCT,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetTimer, SetWindowLongPtrW,
            SetWindowPos, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_MOUSEACTIVATE,
            WM_NCDESTROY, WM_STYLECHANGING, WM_TIMER, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        },
    },
};

/// The overlay's window while it's open.
static WINDOW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The hook on the app in front changing.
static HOOK: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Its corner: `RIGHT` and `BOTTOM`.
static CORNER: AtomicU8 = AtomicU8::new(0);
const RIGHT: u8 = 1;
const BOTTOM: u8 = 2;
/// A game in exclusive full screen was seen while it was open.
static HIDDEN_BY_FULL_SCREEN: AtomicBool = AtomicBool::new(false);

/// The styles it keeps: above the others, out of the taskbar and Alt+Tab,
/// and not activated by a click, so a game keeps the keyboard.
const STYLES: u32 = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
/// Its subclass's id and its timer's, any numbers of BACKCORD's own.
const SUBCLASS: usize = 0xBC0E;
const TIMER: usize = 0xBC0E;
/// How often it's raised again, in milliseconds.
const EVERY: u32 = 1000;
/// From the monitor's edges, in its logical pixels, as `overlay.rs` puts
/// it; at the bottom above where a taskbar would be.
const MARGIN: i32 = 16;

/// Holds `window` as the overlay, in that corner of its monitor. Called on
/// the window's thread, which runs the event loop the hook's calls come
/// through.
pub fn hold(window: HWND, right: bool, bottom: bool) {
    CORNER.store(
        (u8::from(right) * RIGHT) | (u8::from(bottom) * BOTTOM),
        Ordering::Relaxed,
    );
    WINDOW.store(window, Ordering::Relaxed);
    // SAFETY: the window is this thread's and alive while iced runs this;
    // the subclass, the timer and the hook go with it (`follow`'s
    // WM_NCDESTROY). The hook's procedure is called on this thread, out of
    // context, from its message loop.
    unsafe {
        SetWindowSubclass(window, Some(follow), SUBCLASS, 0);
        let styles = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(
            window,
            GWL_EXSTYLE,
            ((styles | STYLES) & !WS_EX_APPWINDOW) as isize,
        );
        SetTimer(window, TIMER, EVERY, None);
        if HOOK.load(Ordering::Relaxed).is_null() {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            HOOK.store(hook, Ordering::Relaxed);
        }
    }
    raise(window);
}

/// Whether a game took the screen in exclusive full screen while the
/// overlay was open.
pub fn hidden_by_full_screen() -> bool {
    HIDDEN_BY_FULL_SCREEN.load(Ordering::Relaxed)
}

/// Hides the sheet Windows keeps behind the window again, as winit did when
/// it made it: whatever loses that, as the screen changing under a game may,
/// leaves it black behind the overlay. One the GPU draws has no such sheet
/// (`iced_runtime::sheet`).
fn see_through(window: HWND) {
    // SAFETY: reads the window's styles, and gives Windows an empty region
    // that is let go of after, as it keeps a copy.
    unsafe {
        let styles = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        if styles & WS_EX_NOREDIRECTIONBITMAP != 0 {
            return;
        }
        let nothing = CreateRectRgn(0, 0, -1, -1);
        let behind = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: 1,
            hRgnBlur: nothing,
            fTransitionOnMaximized: 0,
        };
        DwmEnableBlurBehindWindow(window, &behind);
        DeleteObject(nothing);
    }
}

/// Puts it above every other topmost window, without activating it;
/// not over a game in exclusive full screen, which would leave it.
fn raise(window: HWND) {
    if exclusive_full_screen() {
        if !HIDDEN_BY_FULL_SCREEN.swap(true, Ordering::Relaxed) {
            tracing::info!("a game in exclusive full screen hides the overlay");
        }
        return;
    }
    // SAFETY: only moves the window in the z-order.
    unsafe {
        SetWindowPos(
            window,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// The overlay's messages, seen first.
unsafe extern "system" fn follow(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_TIMER if wparam == TIMER => {
            see_through(window);
            raise(window);
            return 0;
        }
        // A click while it's unlocked leaves the game in front.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // winit sets the styles again as the pointer is let through or onto
        // it: its own stay.
        WM_STYLECHANGING if wparam as i32 == GWL_EXSTYLE => {
            // SAFETY: Windows passes the styles being set, to change.
            let styles = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            styles.styleNew = (styles.styleNew | STYLES) & !WS_EX_APPWINDOW;
        }
        WM_NCDESTROY => {
            // Unless a new overlay took over already, as after its corner
            // changed.
            let last = WINDOW
                .compare_exchange(
                    window,
                    std::ptr::null_mut(),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok();
            let hook: HWINEVENTHOOK = if last {
                HOOK.swap(std::ptr::null_mut(), Ordering::Relaxed)
            } else {
                std::ptr::null_mut()
            };
            // SAFETY: the window's own timer and subclass, and the hook
            // `hold` set, on this thread.
            unsafe {
                if !hook.is_null() {
                    UnhookWinEvent(hook);
                }
                KillTimer(window, TIMER);
                RemoveWindowSubclass(window, Some(follow), SUBCLASS);
            }
        }
        _ => {}
    }
    // SAFETY: the message as Windows sent it, passed on unchanged.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// Whether a game holds the screen in exclusive full screen, as Windows
/// tells apps to keep their notifications back then.
fn exclusive_full_screen() -> bool {
    let mut state = 0;
    // SAFETY: only reads the session's state into a local.
    let read = unsafe { SHQueryUserNotificationState(&mut state) };
    read == 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN
}

/// Another app came to the front: the overlay goes above it, and onto its
/// monitor unless it's there already.
unsafe extern "system" fn foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    front: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let window = WINDOW.load(Ordering::Relaxed);
    if window.is_null() || front.is_null() {
        return;
    }
    if !shell(front) {
        follow_monitor(window, front);
    }
    raise(window);
}

/// Whether `window` is the desktop's or the taskbar's, which don't move
/// the overlay.
fn shell(window: HWND) -> bool {
    let mut class = [0u16; 32];
    // SAFETY: reads the window's class name into the buffer, of its size.
    let length = unsafe {
        if window == GetShellWindow() {
            return true;
        }
        GetClassNameW(window, class.as_mut_ptr(), class.len() as i32)
    };
    let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
    matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

/// Moves the overlay into its corner of `front`'s monitor, when that isn't
/// the one it's on.
fn follow_monitor(window: HWND, front: HWND) {
    // SAFETY: these read the windows' monitors and rectangles into locals,
    // and move the overlay, as window_place.rs does BACKCORD's window.
    unsafe {
        if IsIconic(front) != 0 {
            return;
        }
        let target = MonitorFromWindow(front, MONITOR_DEFAULTTONULL);
        if target.is_null() || target == MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) {
            return;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        let mut frame: RECT = std::mem::zeroed();
        if GetMonitorInfoW(target, &mut info) == 0 || GetWindowRect(window, &mut frame) == 0 {
            return;
        }
        let (mut dpi, mut unused) = (96, 96);
        if GetDpiForMonitor(target, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) != 0 || dpi == 0 {
            dpi = 96;
        }
        // Its size there: Windows scales it to that monitor once it moves.
        let from = GetDpiForWindow(window).max(96) as i32;
        let scaled = |length: i32| length * dpi as i32 / from;
        let corner = CORNER.load(Ordering::Relaxed);
        let (x, y) = place(
            info.rcMonitor,
            scaled(frame.right - frame.left),
            scaled(frame.bottom - frame.top),
            MARGIN * dpi as i32 / 96,
            corner & RIGHT != 0,
            corner & BOTTOM != 0,
        );
        SetWindowPos(
            window,
            HWND_TOPMOST,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Where a window `width` by `height` goes in its corner of `monitor`,
/// `margin` from its edges, four times that from its bottom.
fn place(
    monitor: RECT,
    width: i32,
    height: i32,
    margin: i32,
    right: bool,
    bottom: bool,
) -> (i32, i32) {
    let x = if right {
        monitor.right - width - margin
    } else {
        monitor.left + margin
    };
    let y = if bottom {
        monitor.bottom - height - margin * 4
    } else {
        monitor.top + margin
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_goes_in_its_corner_of_the_monitor() {
        let monitor = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        assert_eq!(place(monitor, 300, 460, 16, false, false), (1936, 16));
        assert_eq!(place(monitor, 300, 460, 16, true, true), (3524, 556));
    }
}
