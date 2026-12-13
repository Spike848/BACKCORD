//! Window Material on Windows 11: the system backdrop (Mica, Acrylic or
//! Tabbed) behind the window, which BACKCORD made see-through as it
//! started (`backcord-iced/src/mq10.rs`), with the frame stretched over
//! all of it so the backdrop fills the client area too. Black Glass asks
//! for no backdrop (1), the frame's stretch taken back, so the desktop
//! shows through the window, sharp or under its own blur: the window kept
//! out of screen captures and what's behind it taken from the screen small
//! ([`exclude`], [`take`]; `backcord-iced/src/glass_blur.rs` blurs it);
//! or for Acrylic where it can't keep the window out of captures. Before
//! Windows 11 22H2 the backdrop attribute isn't there and the window
//! stays as it was.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicIsize, Ordering},
};

use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleDC,
            CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HALFTONE, RGBQUAD,
            ReleaseDC, SRCCOPY, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
        },
    },
    UI::WindowsAndMessaging::{
        GetClientRect, IsIconic, IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
        WDA_NONE,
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

/// The window Black Glass's own blur keeps out of screen captures, while
/// it does (its handle as a number; 0 for none).
static BEHIND: AtomicIsize = AtomicIsize::new(0);

/// Keeps `window` out of screen captures while `on`
/// (`WDA_EXCLUDEFROMCAPTURE`, Windows 10 2004 on), so what's behind it can
/// be taken from the screen without it ([`take`]); back in them while off.
/// Whether it's kept out now.
pub fn exclude(window: HWND, on: bool) -> bool {
    let affinity = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    // SAFETY: the handle is the window's, alive while iced runs this.
    let done = unsafe { SetWindowDisplayAffinity(window, affinity) } != 0;
    let kept = on && done;
    BEHIND.store(if kept { window as isize } else { 0 }, Ordering::Relaxed);
    if on && !done {
        tracing::debug!("Windows did not keep the window out of screen captures");
    }
    kept
}

/// What's on the screen behind the window [`exclude`] keeps out of
/// captures, `step` times smaller each way (GDI's halftone averages it
/// down as it's taken), RGBA; none while it's minimized or hidden.
pub fn take(step: u32) -> Option<backcord_iced::Behind> {
    let window = BEHIND.load(Ordering::Relaxed) as HWND;
    if window.is_null() {
        return None;
    }
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: the handle was the window's; a gone one fails these calls,
    // which is checked. The rect and point are written as the calls say.
    let shown = unsafe {
        IsIconic(window) == 0
            && IsWindowVisible(window) != 0
            && GetClientRect(window, &raw mut client) != 0
            && ClientToScreen(window, &raw mut at) != 0
    };
    let (width, height) = (client.right - client.left, client.bottom - client.top);
    if !shown || width <= 0 || height <= 0 {
        return None;
    }
    let (small_width, small_height) = backcord_iced::behind_size(width as u32, height as u32, step);
    let (small_width, small_height) = (small_width as i32, small_height as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: small_width,
            // Top-down rows.
            biHeight: -small_height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    let count = (small_width * small_height) as usize * 4;
    // SAFETY: the screen's device context and a memory one of its own,
    // with a bitmap of the size asked, each let go before returning; the
    // bitmap's bits are read while it lives, `count` bytes as made.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let memory = CreateCompatibleDC(screen);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            memory,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            std::ptr::null_mut(),
            0,
        );
        let mut taken = None;
        if !memory.is_null() && !bitmap.is_null() && !bits.is_null() {
            let before = SelectObject(memory, bitmap);
            SetStretchBltMode(memory, HALFTONE);
            SetBrushOrgEx(memory, 0, 0, std::ptr::null_mut());
            let done = StretchBlt(
                memory,
                0,
                0,
                small_width,
                small_height,
                screen,
                at.x,
                at.y,
                width,
                height,
                SRCCOPY,
            );
            if done != 0 {
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), count);
                let mut rgba = Vec::with_capacity(count);
                for pixel in pixels.chunks_exact(4) {
                    rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
                }
                taken = Some(backcord_iced::Behind {
                    width: small_width as u32,
                    height: small_height as u32,
                    rgba,
                });
            }
            SelectObject(memory, before);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !memory.is_null() {
            DeleteDC(memory);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        taken
    }
}
