//! Windows' own animation of a window going to the taskbar and back, and
//! taking the whole work area and back, for BACKCORD's windows, where it's turned off for the whole PC ("Animate
//! windows when minimizing and maximizing", as "best performance" leaves it):
//! without it the window goes and comes back in one frame. Windows reads that
//! setting as each window changes so, and it's on for that one
//! call and off again right after it: nothing is written to the registry and
//! no other program is told. Left alone with BACKCORD's own animations off
//! (Phoenix animations, Reduce motion).
//!
//! Snapping with Win and an arrow isn't among them: Windows sends the window
//! no command before it, as it does for the three above, only the moves
//! themselves, already on their way (WM_WINDOWPOSCHANGING). The setting would
//! have to be on beforehand, all the time, for every program.

use std::cell::Cell;

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            ANIMATIONINFO, IsIconic, IsZoomed, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE,
            SPI_GETANIMATION, SPI_SETANIMATION, SendMessageW, SystemParametersInfoW, WM_NCDESTROY,
            WM_QUERYOPEN, WM_SYSCOMMAND, WM_WINDOWPOSCHANGED,
        },
    },
};

/// The subclass's id on the window, any number of BACKCORD's own but the
/// others' (`system_settings.rs` and the like).
const SUBCLASS: usize = 0xBC31;

thread_local! {
    /// Held from Windows asking whether the window may open until it did:
    /// one restored by another program's call sends no command.
    static OPENING: Cell<Option<Animated>> = const { Cell::new(None) };
}

/// The setting on, until it's dropped.
struct Animated;

impl Animated {
    /// None where it's on already, or nothing is to move.
    fn now() -> Option<Self> {
        if !backcord_iced::windows_move() || animates() != Some(false) {
            return None;
        }
        animate(true).then_some(Self)
    }
}

impl Drop for Animated {
    fn drop(&mut self) {
        if !animate(false) {
            tracing::warn!("Windows kept its minimize animation on until the next sign-in");
        }
    }
}

fn info(on: bool) -> ANIMATIONINFO {
    ANIMATIONINFO {
        cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
        iMinAnimate: on.into(),
    }
}

/// Whether Windows animates windows as they're minimized.
fn animates() -> Option<bool> {
    let mut info = info(false);
    // SAFETY: only writes the structure passed, of the size it says.
    let read =
        unsafe { SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, (&raw mut info).cast(), 0) };
    (read != 0).then_some(info.iMinAnimate != 0)
}

/// Sets it for this session only, telling nobody; whether Windows did.
fn animate(on: bool) -> bool {
    let mut info = info(on);
    // SAFETY: only reads the structure passed, of the size it says.
    unsafe { SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, (&raw mut info).cast(), 0) != 0 }
}

/// A window was made: it's animated from now on. On its thread.
pub fn attach(window: HWND) {
    // SAFETY: the window is this thread's; setting the subclass again only
    // replaces it.
    unsafe { SetWindowSubclass(window, Some(follow), SUBCLASS, 0) };
}

/// Minimizes `window`, or brings it back, as its title bar's menu does.
pub fn minimize(window: HWND, minimized: bool) {
    // SAFETY: the window is this thread's; the command carries no pointers.
    unsafe {
        if (IsIconic(window) != 0) != minimized {
            let command = if minimized { SC_MINIMIZE } else { SC_RESTORE };
            SendMessageW(window, WM_SYSCOMMAND, command as WPARAM, 0);
        }
    }
}

/// Maximizes `window`, or restores one that is, the same way.
pub fn toggle_maximize(window: HWND) {
    // SAFETY: as above.
    unsafe {
        let command = if IsZoomed(window) == 0 {
            SC_MAXIMIZE
        } else {
            SC_RESTORE
        };
        SendMessageW(window, WM_SYSCOMMAND, command as WPARAM, 0);
    }
}

/// Whether the command is to minimize, maximize or restore. Windows keeps its own notes
/// in the lowest four bits.
fn moves(command: WPARAM) -> bool {
    matches!(
        command as u32 & 0xFFF0,
        SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE
    )
}

unsafe extern "system" fn follow(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let _animated = match message {
        WM_SYSCOMMAND if moves(wparam) => Animated::now(),
        WM_QUERYOPEN => {
            if let Some(animated) = Animated::now() {
                OPENING.set(Some(animated));
            }
            None
        }
        WM_WINDOWPOSCHANGED => OPENING.take(),
        WM_NCDESTROY => {
            // SAFETY: the window's own subclass, taken off as it goes.
            unsafe { RemoveWindowSubclass(window, Some(follow), SUBCLASS) };
            OPENING.take()
        }
        _ => None,
    };
    // SAFETY: the message as Windows sent it, passed on unchanged.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_MOVE};

    #[test]
    fn only_a_change_of_the_windows_state_is_animated() {
        assert!(moves(SC_MAXIMIZE as WPARAM));
        assert!(moves(SC_MINIMIZE as WPARAM) && moves(SC_RESTORE as WPARAM));
        assert!(moves(SC_RESTORE as WPARAM | 2), "from the taskbar");
        assert!(!moves(SC_MOVE as WPARAM) && !moves(SC_CLOSE as WPARAM));
    }
}
