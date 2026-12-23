//! Windows signing out, restarting or shutting down (`WM_ENDSESSION`): it
//! ends BACKCORD without closing its window, so what changed last was lost,
//! up to two minutes of it. A window of BACKCORD's own hears it, never shown
//! and on a thread of its own, as in the tray there's no other; Windows waits
//! for its answer, a few seconds at most, and by then all is written.
//!
//! The same window hears Windows being locked and the computer going to
//! sleep, for App Lock.

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND,
            RegisterClassExW, WM_ENDSESSION, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSEXW,
            WS_EX_TOOLWINDOW, WS_POPUP, WTS_SESSION_LOCK,
        },
    },
    w,
};

/// The window's event loop, once there's one to tell.
static TELL: std::sync::OnceLock<backcord_iced::Tell> = std::sync::OnceLock::new();

/// Tells `tell` of Windows locked, or going to sleep, from now.
pub fn tell(tell: backcord_iced::Tell) {
    let _ = TELL.set(tell);
}

/// Listens for as long as BACKCORD runs.
pub fn watch() {
    let listening = std::thread::Builder::new()
        .name("backcord-session-end".into())
        .spawn(listen);
    if let Err(error) = listening {
        tracing::warn!(%error, "could not listen for Windows shutting down");
    }
}

fn listen() {
    let class_name = w!("BACKCORD.SessionEnd");
    // SAFETY: the class names this module's procedure and no other data, and
    // the window and its messages stay on this thread. It's a top-level
    // window, as a message-only one isn't told of the session's end.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class_name,
            ..std::mem::zeroed()
        };
        RegisterClassExW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            class_name,
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "could not listen for Windows shutting down"
            );
            return;
        }
        if WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) == 0 {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "could not listen for Windows being locked"
            );
        }
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Zero says another program kept the session from ending.
    if message == WM_ENDSESSION && wparam != 0 {
        tracing::info!("Windows ends the session: saving");
        backcord_iced::save_last();
        return 0;
    }
    let left = message == WM_WTSSESSION_CHANGE && wparam == WTS_SESSION_LOCK as usize
        || message == WM_POWERBROADCAST && wparam == PBT_APMSUSPEND as usize;
    if left && let Some(tell) = TELL.get() {
        tell(backcord_iced::Heard::Left);
    }
    // SAFETY: the message as Windows sent it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
