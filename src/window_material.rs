//! Window Material on Windows 11: the system backdrop (Mica, Acrylic or
//! Tabbed) behind the window, which BACKCORD made see-through as it
//! started (`backcord-iced/src/look_extras.rs`), with the frame stretched over
//! all of it so the backdrop fills the client area too. Black Glass asks
//! for Acrylic the same way while its Glass blur is above 0, or for no
//! backdrop (1) at 0, the frame's stretch taken back, so the desktop shows
//! sharp through the window. Before
//! Windows 11 22H2 the backdrop attribute isn't there and the window
//! stays as it was.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Dwm::DwmSetWindowAttribute,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_STYLE, GetWindowLongPtrW, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
            SetWindowPos, WM_NCDESTROY, WM_STYLECHANGING, WS_SYSMENU,
        },
    },
};

/// `DWMWA_SYSTEMBACKDROP_TYPE` and `DWMWA_USE_IMMERSIVE_DARK_MODE`.
const SYSTEMBACKDROP_TYPE: u32 = 38;
const IMMERSIVE_DARK_MODE: u32 = 20;

/// `MARGINS`, which windows-sys keeps behind a feature of its own.
#[repr(C)]
struct Margins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[link(name = "dwmapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn DwmExtendFrameIntoClientArea(window: *mut c_void, margins: *const Margins) -> i32;
}

/// `DWMSBT_NONE`: no system backdrop.
const NONE: u8 = 1;

/// Gives `window` the backdrop `kind` (1 none, 2 Mica, 3 Acrylic, 4
/// Tabbed), in its dark or light version. A backdrop fills the frame
/// stretched over the whole window; none takes the stretch back, so a
/// window going from Acrylic to none shows the desktop itself. Windows'
/// own caption buttons stay hidden under BACKCORD's title bar
/// ([`caption_buttons`]).
pub fn set(window: HWND, kind: u8, dark: bool, own_title_bar: bool) {
    let over = if kind == NONE { 0 } else { -1 };
    caption_buttons(window, kind == NONE || !own_title_bar);
    let kind = i32::from(kind);
    let dark = i32::from(dark);
    let margins = Margins {
        left: over,
        right: over,
        top: over,
        bottom: over,
    };
    // SAFETY: the handle is the window's, alive while iced runs this; each
    // attribute is read from the i32 passed, of its size, and the margins
    // from the struct passed.
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            std::mem::size_of_val(&dark) as u32,
        );
        DwmExtendFrameIntoClientArea(window, &raw const margins);
        DwmSetWindowAttribute(
            window,
            SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            std::mem::size_of_val(&kind) as u32,
        )
    };
    if result != 0 {
        tracing::debug!(result, "Windows did not take the window's material");
    }
}

/// The window's style was logged once.
static STYLE_LOGGED: AtomicBool = AtomicBool::new(false);

/// The id of the subclass keeping Windows' caption buttons hidden.
const SUBCLASS: usize = 0xBC1A;

/// On a window with BACKCORD's own title bar, the frame stretched over it
/// has Windows draw its own minimise, maximise and close buttons in the top
/// corner, under BACKCORD's: winit keeps `WS_CAPTION` and `WS_SYSMENU` on
/// such a window (it only hides the frame, in `WM_NCCALCSIZE`), and the
/// buttons show while `WS_SYSMENU` does. So it's taken off while the frame
/// is stretched under BACKCORD's own title bar and put back otherwise
/// (`shown`). winit sets the whole style again as the window is shown,
/// maximized, restored or minimized: a subclass of the window ([`keep`])
/// takes `WS_SYSMENU` out of each new style while the buttons are
/// hidden. The style is logged as it changes, and the first time.
fn caption_buttons(window: HWND, shown: bool) {
    // SAFETY: the handle is the window's, alive while iced runs this, on
    // the window's thread; its style is read and written whole, and the
    // frame told it changed. Setting the subclass again only changes
    // whether it hides the buttons.
    unsafe {
        SetWindowSubclass(window, Some(keep), SUBCLASS, usize::from(!shown));
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        let wanted = if shown {
            style | WS_SYSMENU
        } else {
            style & !WS_SYSMENU
        };
        let first = !STYLE_LOGGED.swap(true, Ordering::Relaxed);
        if wanted == style {
            if first {
                tracing::info!(
                    style = format!("{style:#010x}"),
                    caption_buttons = shown,
                    "the window's style, kept"
                );
            }
            return;
        }
        SetWindowLongPtrW(window, GWL_STYLE, wanted as isize);
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOOWNERZORDER
                | SWP_NOACTIVATE,
        );
        let now = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        tracing::info!(
            before = format!("{style:#010x}"),
            after = format!("{now:#010x}"),
            caption_buttons = now & WS_SYSMENU != 0,
            "the window's style set: Windows' own caption buttons shown only with WS_SYSMENU"
        );
    }
}

/// The window's subclass: while `hidden` says so, the style winit sets
/// keeps `WS_SYSMENU` out ([`caption_buttons`]).
unsafe extern "system" fn keep(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    hidden: usize,
) -> LRESULT {
    match message {
        WM_STYLECHANGING if hidden != 0 && wparam as i32 == GWL_STYLE => {
            // SAFETY: Windows passes the styles being set, to change.
            let styles = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            styles.styleNew &= !WS_SYSMENU;
        }
        WM_NCDESTROY => {
            // SAFETY: the window's own subclass, on its thread.
            unsafe { RemoveWindowSubclass(window, Some(keep), SUBCLASS) };
        }
        _ => {}
    }
    // SAFETY: the message as Windows passed it, on to the window.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
