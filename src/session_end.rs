//! Windows signing out, restarting or shutting down (`WM_ENDSESSION`): it
//! ends BACKCORD without closing its window, so what changed last was lost,
//! up to two minutes of it. A window of BACKCORD's own hears it, never shown
//! and on a thread of its own, as in the tray there's no other; Windows waits
//! for its answer, a few seconds at most, and by then all is written.
//!
//! The same window hears Windows being locked and the computer going to
//! sleep, for App Lock, what hides every window (`src/window_unseen.rs`),
//! and the uninstaller asking BACKCORD to quit
//! (`src/uninstall.rs`). And the computer going on its battery or off it,
//! for Battery mode (`src/power.rs`).

use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW, GetMessageW,
            GetWindowThreadProcessId, MSG, PBT_APMSUSPEND, PostMessageW, RegisterClassExW, WM_APP,
            WM_ENDSESSION, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW,
            WS_POPUP, WTS_SESSION_LOCK,
        },
    },
    core::PCWSTR,
    w,
};

/// The window's class, by which the uninstaller finds it.
const CLASS: PCWSTR = w!("BACKCORD.SessionEnd");

/// Asks BACKCORD to quit, as it's being uninstalled.
const QUIT: u32 = WM_APP + 1;

/// Whether the uninstaller asked BACKCORD to quit.
static UNINSTALLING: AtomicBool = AtomicBool::new(false);

/// Whether BACKCORD quits to be uninstalled, so an update that waited
/// mustn't put it back.
pub fn uninstalling() -> bool {
    UNINSTALLING.load(Ordering::Relaxed)
}

/// Asks the BACKCORDs with these process `ids` to quit, as the tray's Quit
/// does.
pub fn ask_to_quit(ids: &[u32]) {
    let mut window: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: the class is a constant string, and `window` null or the
        // window found last.
        window = unsafe { FindWindowExW(std::ptr::null_mut(), window, CLASS, std::ptr::null()) };
        if window.is_null() {
            return;
        }
        let mut id = 0;
        // SAFETY: only writes the id passed.
        unsafe { GetWindowThreadProcessId(window, &mut id) };
        if ids.contains(&id) {
            // SAFETY: the message carries no pointers.
            unsafe { PostMessageW(window, QUIT, 0, 0) };
        }
    }
}

/// The window's event loop, once there's one to tell.
static TELL: std::sync::OnceLock<backcord_iced::Tell> = std::sync::OnceLock::new();

/// Tells `tell` of Windows locked, or going to sleep, from now, and of the
/// battery, as it is and as it changes.
pub fn tell(tell: backcord_iced::Tell) {
    crate::power::look(TELL.get_or_init(|| tell));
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
    let class_name = CLASS;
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
        crate::window_unseen::listen(window);
        crate::power::listen(window);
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
        crate::update::trial::session_ends();
        return 0;
    }
    if message == QUIT {
        tracing::info!("BACKCORD is being uninstalled: quitting");
        UNINSTALLING.store(true, Ordering::Relaxed);
        if let Some(tell) = TELL.get() {
            tell(backcord_iced::Heard::Tray(backcord_iced::TrayChoice::Quit));
        }
        return 0;
    }
    crate::window_unseen::heard(message, wparam, lparam);
    if crate::power::changed(message, wparam)
        && let Some(tell) = TELL.get()
    {
        crate::power::look(tell);
    }
    let left = message == WM_WTSSESSION_CHANGE && wparam == WTS_SESSION_LOCK as usize
        || message == WM_POWERBROADCAST && wparam == PBT_APMSUSPEND as usize;
    if left && let Some(tell) = TELL.get() {
        tell(backcord_iced::Heard::Left);
    }
    // SAFETY: the message as Windows sent it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
