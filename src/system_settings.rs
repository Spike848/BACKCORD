//! Windows tells every window when one of its settings changes
//! (`WM_SETTINGCHANGE`): its animations, a contrast theme, the text's size,
//! light or dark apps. BACKCORD's window hears it here and asks for them
//! again then (`Heard::System`), so nothing looks on a timer.

use std::{cell::RefCell, sync::Arc};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_NCDESTROY, WM_SETTINGCHANGE},
    },
};

/// What a change is told to.
pub type Changed = Arc<dyn Fn() + Send + Sync>;

/// The subclass's id on the window, any number of BACKCORD's own but the
/// others' (`taskbar_call_buttons.rs` and the like).
const SUBCLASS: usize = 0xBC21;

thread_local! {
    /// On the UI thread, which makes the window and runs its messages.
    static CHANGED: RefCell<Option<Changed>> = const { RefCell::new(None) };
}

/// The window was made: the settings' changes are heard from now on.
pub fn attach(window: HWND, changed: Changed) {
    CHANGED.replace(Some(changed));
    // SAFETY: the window is this thread's; setting the subclass again only
    // replaces it.
    unsafe { SetWindowSubclass(window, Some(follow), SUBCLASS, 0) };
}

unsafe extern "system" fn follow(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_SETTINGCHANGE => {
            let changed = CHANGED.with_borrow(Clone::clone);
            if let Some(changed) = changed {
                changed();
            }
        }
        // SAFETY: the window's own subclass, taken off as it goes.
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(window, Some(follow), SUBCLASS);
        },
        _ => {}
    }
    // SAFETY: the message as Windows sent it, passed on unchanged.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
