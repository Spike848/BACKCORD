//! The window's corners on Windows while BACKCORD draws its own title bar:
//! cut round to Appearance's radius by a window region, as the window
//! changes size, monitor or state. Windows 11's own rounding
//! (`DWMWA_WINDOW_CORNER_PREFERENCE`) takes no radius, can be turned off for
//! the whole desktop, and leaves a window without its frame square.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromWindow, SetWindowRgn,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{GetWindowRect, IsIconic, IsZoomed, WM_WINDOWPOSCHANGED},
    },
};

/// The radius asked for, in the window's logical pixels; `NONE` while the
/// window keeps no region.
static RADIUS: AtomicU32 = AtomicU32::new(NONE);
const NONE: u32 = u32::MAX;

/// The shape last given (width, height and radius in physical pixels),
/// so a move that changes none of them cuts nothing again.
static SHAPE: AtomicU64 = AtomicU64::new(0);

/// The subclass's id on the window, any number of BACKCORD's own.
const SUBCLASS: usize = 0xBC0C;

/// Cuts `window`'s corners round by `radius` logical pixels, or gives it
/// back its whole rectangle with `None`. While the window is maximized or
/// covers its monitor its corners stay square, as Windows draws such.
/// Called on the window's thread.
pub fn round(window: HWND, radius: Option<u8>) {
    RADIUS.store(radius.map_or(NONE, u32::from), Ordering::Relaxed);
    SHAPE.store(0, Ordering::Relaxed);
    if radius.is_some() {
        // SAFETY: the window is this thread's; setting the same subclass
        // again only replaces it.
        unsafe { SetWindowSubclass(window, Some(follow), SUBCLASS, 0) };
        cut(window);
    } else {
        // SAFETY: as above; no region gives the window its rectangle.
        unsafe { SetWindowRgn(window, std::ptr::null_mut(), 1) };
    }
}

/// The window's messages, seen first: once Windows has moved, sized,
/// maximized or restored it (a monitor's scale changing sizes it too),
/// its corners are cut again to fit.
unsafe extern "system" fn follow(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: the message as Windows sent it, passed on unchanged.
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    if message == WM_WINDOWPOSCHANGED && RADIUS.load(Ordering::Relaxed) != NONE {
        cut(window);
    }
    result
}

/// Gives the window the region its size, state and scale ask for, unless
/// it has it already.
fn cut(window: HWND) {
    let radius = RADIUS.load(Ordering::Relaxed);
    // SAFETY: these only read the window's state and rectangle.
    let (frame, square, dpi) = unsafe {
        if radius == NONE || IsIconic(window) != 0 {
            return;
        }
        let mut frame = RECT::default();
        if GetWindowRect(window, &mut frame) == 0 {
            return;
        }
        let square = IsZoomed(window) != 0 || covers_monitor(window, &frame);
        (frame, square, GetDpiForWindow(window).max(96))
    };
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let pixels = if square {
        0
    } else {
        shape_radius(radius, dpi, width, height)
    };
    let shape = u64::from(width as u32) << 40 | u64::from(height as u32) << 16 | u64::from(pixels);
    if SHAPE.swap(shape, Ordering::Relaxed) == shape {
        return;
    }
    // SAFETY: the region made is handed to the window, which owns it
    // from then on; one it didn't take is deleted. No region (square)
    // gives the window its whole rectangle.
    unsafe {
        if pixels == 0 {
            SetWindowRgn(window, std::ptr::null_mut(), 1);
            return;
        }
        // The region's right and bottom are past its last pixel, and its
        // ellipse's size is the corners' diameter.
        let diameter = pixels as i32 * 2;
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

/// Whether the window covers its whole monitor, as full screen.
///
/// # Safety
/// `window` is a live window.
unsafe fn covers_monitor(window: HWND, frame: &RECT) -> bool {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a MONITORINFO with its size set, as the call asks.
    let read = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    } != 0;
    let whole = info.rcMonitor;
    read && (frame.left, frame.top, frame.right, frame.bottom)
        == (whole.left, whole.top, whole.right, whole.bottom)
}

/// The corners' radius in physical pixels: `radius` logical ones at the
/// monitor's `dpi`, no more than half the window's shorter side.
fn shape_radius(radius: u32, dpi: u32, width: i32, height: i32) -> u32 {
    let scaled = (radius * dpi + 48) / 96;
    scaled.min((width.min(height).max(0) / 2) as u32)
}

#[cfg(test)]
mod tests {
    use super::shape_radius;

    #[test]
    fn the_radius_follows_the_monitors_scale_and_fits_the_window() {
        assert_eq!(shape_radius(8, 96, 1120, 760), 8);
        assert_eq!(shape_radius(8, 144, 1120, 760), 12);
        assert_eq!(shape_radius(5, 120, 1120, 760), 6);
        assert_eq!(shape_radius(16, 192, 40, 20), 10);
        assert_eq!(shape_radius(0, 192, 1120, 760), 0);
    }
}
