//! Window Material on Windows 11: the system backdrop (Mica, Acrylic or
//! Tabbed) behind the window, which BACKCORD made see-through as it
//! started (`backcord-iced/src/mq10.rs`), with the frame stretched over
//! all of it so the backdrop fills the client area too. Black Glass asks
//! for Acrylic the same way while its Glass blur is above 0, or for no
//! backdrop (1) at 0, the frame's stretch taken back, so the desktop shows
//! sharp through the window. Before
//! Windows 11 22H2 the backdrop attribute isn't there and the window
//! stays as it was.

use std::ffi::c_void;

use windows_sys::Win32::{Foundation::HWND, Graphics::Dwm::DwmSetWindowAttribute};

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
/// window going from Acrylic to none shows the desktop itself.
pub fn set(window: HWND, kind: u8, dark: bool) {
    let over = if kind == NONE { 0 } else { -1 };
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
