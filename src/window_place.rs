//! Where the window's frame is on the desktop, and putting the next window
//! there, on Windows, which tells where the monitors are, and the size of
//! the windows of BACKCORD's own that iced doesn't make.

use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
        MonitorFromRect, MonitorFromWindow,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    },
};

/// How much of the frame's top must show on a monitor to keep the window
/// where it was: about the title bar, by which it's moved.
const TITLE_BAR: i32 = 32;

/// What a monitor says of itself: its whole rectangle, and the work area
/// the taskbar leaves.
fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a MONITORINFO with its size set, as the call asks.
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info)
}

/// The window's frame, in the desktop's pixels.
fn frame(window: HWND) -> Option<RECT> {
    let mut frame = RECT::default();
    // SAFETY: only writes the rectangle passed.
    (unsafe { GetWindowRect(window, &mut frame) } != 0).then_some(frame)
}

/// The frame's top left corner while the window is neither maximized,
/// minimized, when Windows puts it far off screen, nor full screen, when
/// it covers its monitor.
pub fn read(window: HWND) -> Option<[i32; 2]> {
    // SAFETY: these only read the window's state; the handle is the
    // window's, alive while the window's thread runs this.
    if unsafe { IsIconic(window) != 0 || IsZoomed(window) != 0 } {
        return None;
    }
    let frame = frame(window)?;
    // SAFETY: as above.
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let covers = monitor_info(monitor).is_some_and(|info| {
        let whole = info.rcMonitor;
        (frame.left, frame.top, frame.right, frame.bottom)
            == (whole.left, whole.top, whole.right, whole.bottom)
    });
    (!covers).then_some([frame.left, frame.top])
}

/// Puts a window not yet shown at `at`, unless its title bar would show on
/// no monitor there, as after one was unplugged: it's fitted where Windows
/// made it then, as [`fit`] does. At `at` it's only shrunk to the work
/// area of its monitor, if it no longer fits there: a place partly off the
/// edge was the person's choice.
pub fn put(window: HWND, at: [i32; 2]) {
    let Some(made) = frame(window) else {
        return;
    };
    let (width, height) = (made.right - made.left, made.bottom - made.top);
    let rect = |height: i32| RECT {
        left: at[0],
        top: at[1],
        right: at[0].saturating_add(width),
        bottom: at[1].saturating_add(height),
    };
    // SAFETY: these only read the rectangle passed and the window's place.
    let (monitor, kept) = unsafe {
        if MonitorFromRect(&rect(TITLE_BAR), MONITOR_DEFAULTTONULL).is_null() {
            (MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), None)
        } else {
            (
                MonitorFromRect(&rect(height), MONITOR_DEFAULTTONEAREST),
                Some(at),
            )
        }
    };
    settle(window, made, monitor, kept);
}

/// Moves and shrinks a window not yet shown, with no place kept, where it
/// must to fit the work area of the monitor Windows made it on: at 150% on
/// a 1080p one, the first window's foot was off the screen.
pub fn fit(window: HWND) {
    let Some(made) = frame(window) else {
        return;
    };
    // SAFETY: only reads the window's place.
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    settle(window, made, monitor, None);
}

/// Gives a window Windows made at `made` its [`first_frame`] on `monitor`.
fn settle(window: HWND, made: RECT, monitor: HMONITOR, kept: Option<[i32; 2]>) {
    let (width, height) = (made.right - made.left, made.bottom - made.top);
    let [x, y] = kept.unwrap_or([made.left, made.top]);
    let [x, y, width, height] = monitor_info(monitor).map_or([x, y, width, height], |info| {
        first_frame(info.rcWork, kept, made)
    });
    // SAFETY: moves and sizes the window whose handle this is, from its
    // own thread.
    unsafe {
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Gives a window not yet shown a frame of `width` by `height` logical
/// pixels, as Windows makes one of so many physical ones, moved and shrunk
/// where it must to fit its monitor's work area.
pub fn size(window: HWND, width: i32, height: i32) {
    let Some(made) = frame(window) else {
        return;
    };
    // SAFETY: these only read the window's monitor and its scale.
    let (monitor, dpi) = unsafe {
        (
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            GetDpiForWindow(window).max(96) as i32,
        )
    };
    let Some(info) = monitor_info(monitor) else {
        return;
    };
    let [x, y, width, height] = fitted(
        info.rcWork,
        [made.left, made.top],
        width * dpi / 96,
        height * dpi / 96,
    );
    // SAFETY: as in `put`.
    unsafe {
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Where a window Windows made at `made` shows first: at the place `kept`,
/// only shrunk to the `work` area, or without one, all of it in there. Its
/// left, top, width and height.
fn first_frame(work: RECT, kept: Option<[i32; 2]>, made: RECT) -> [i32; 4] {
    let at = kept.unwrap_or([made.left, made.top]);
    let fits = fitted(work, at, made.right - made.left, made.bottom - made.top);
    match kept {
        Some([x, y]) => [x, y, fits[2], fits[3]],
        None => fits,
    }
}

/// A frame of `width` by `height` at `at`, or as near as keeps it in the
/// `work` area: its left, top, width and height.
fn fitted(work: RECT, at: [i32; 2], width: i32, height: i32) -> [i32; 4] {
    let width = width.min(work.right - work.left);
    let height = height.min(work.bottom - work.top);
    [
        at[0].min(work.right - width).max(work.left),
        at[1].min(work.bottom - height).max(work.top),
        width,
        height,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_fits_the_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(fitted(work, [26, 26], 480, 760), [26, 26, 480, 760]);
        // At 200%, too tall for the monitor and too far right.
        assert_eq!(fitted(work, [1200, 300], 960, 1520), [960, 0, 960, 1040]);
    }

    #[test]
    fn a_window_with_no_place_shows_whole_and_a_kept_place_stands() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        let made = |width: i32, height: i32| RECT {
            left: 39,
            top: 39,
            right: 39 + width,
            bottom: 39 + height,
        };
        // The first window at 150% on a 1080p monitor.
        assert_eq!(
            first_frame(work, None, made(1680, 1140)),
            [39, 0, 1680, 1032]
        );
        // One that would fit, were it higher up.
        assert_eq!(
            first_frame(work, None, made(1400, 1000)),
            [39, 32, 1400, 1000]
        );
        // One that fits is neither moved nor grown.
        assert_eq!(
            first_frame(work, None, made(1120, 760)),
            [39, 39, 1120, 760]
        );
        // Left partly off the edge, it goes back there.
        assert_eq!(
            first_frame(work, Some([1500, 600]), made(1120, 1140)),
            [1500, 600, 1120, 1032]
        );
    }
}
