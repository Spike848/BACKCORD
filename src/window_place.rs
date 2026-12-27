//! Where the window's frame is on the desktop, and putting the next window
//! there, on Windows, which tells where the monitors are, and the size of
//! the windows of BACKCORD's own that iced doesn't make.

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::{
            GetSystemMetrics, GetWindowRect, IsIconic, IsZoomed, SM_CMONITORS, SW_MAXIMIZE,
            SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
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
    let Some(info) = monitor_info(monitor) else {
        go(window, [x, y, width, height]);
        return;
    };
    let asked = first_frame(info.rcWork, kept, made);
    go(window, asked);
    // On a monitor of another scale it took that one's size as it came
    // there, within the call: it's fitted again.
    if let Some(now) = frame(window)
        && sides(now) != asked
    {
        go(window, first_frame(info.rcWork, kept, now));
    }
}

/// A frame's left, top, width and height.
fn sides(frame: RECT) -> [i32; 4] {
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    [frame.left, frame.top, width, height]
}

/// Gives the window a frame: its left, top, width and height.
fn go(window: HWND, [x, y, width, height]: [i32; 4]) {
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

/// How many monitors show the desktop.
pub fn monitors() -> usize {
    // SAFETY: only reads a number Windows keeps.
    let count = unsafe { GetSystemMetrics(SM_CMONITORS) };
    usize::try_from(count).unwrap_or(1).max(1)
}

/// Lets go of the mouse a window of this thread took as its button went down,
/// so the window under the pointer hears of it.
pub fn release_mouse() {
    // SAFETY: it takes nothing, and changes only which of this thread's
    // windows has the mouse. winit hears of it (`WM_CAPTURECHANGED`) and
    // counts no button as held.
    unsafe { ReleaseCapture() };
}

/// Whether the mouse's left or right button is down: which of them clicks is
/// the person's choice, and this tells the button itself.
pub fn mouse_held() -> bool {
    [VK_LBUTTON, VK_RBUTTON].into_iter().any(|button| {
        // SAFETY: only reads whether a button is down now.
        let state = unsafe { GetAsyncKeyState(i32::from(button)) };
        state < 0
    })
}

/// Adds a monitor to the list `EnumDisplayMonitors` was given.
unsafe extern "system" fn add_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    list: LPARAM,
) -> windows_sys::core::BOOL {
    // SAFETY: `list` is the vector `to_other_monitor` holds while it's
    // called, and nothing else reaches it meanwhile.
    let list = unsafe { &mut *(list as *mut Vec<HMONITOR>) };
    list.push(monitor);
    1
}

/// Moves a shown window to the monitor after its own, round to the first,
/// to the same part of its work area. A maximized one is maximized there.
pub fn to_other_monitor(window: HWND) {
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only adds to `all`, which outlives the call; the
    // rest only read the window's place.
    let own = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add_monitor),
            &raw mut all as LPARAM,
        );
        MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
    };
    let at = all.iter().position(|each| *each == own).unwrap_or(0);
    let Some(&next) = all.get((at + 1) % all.len().max(1)) else {
        return;
    };
    if next == own {
        return;
    }
    // SAFETY: these read and change the window whose handle this is, from
    // its own thread.
    let maximized = unsafe { IsZoomed(window) != 0 };
    if maximized {
        // SAFETY: as above.
        unsafe { ShowWindow(window, SW_RESTORE) };
    }
    if let (Some(from), Some(to), Some(was)) =
        (monitor_info(own), monitor_info(next), frame(window))
    {
        let asked = across(from.rcWork, to.rcWork, was);
        go(window, asked);
        // As in `settle`: of another scale, it's of another size now.
        if let Some(now) = frame(window)
            && sides(now) != asked
        {
            let [.., width, height] = sides(now);
            let [x, y, ..] = asked;
            go(window, fitted(to.rcWork, [x, y], width, height));
        }
    }
    if maximized {
        // SAFETY: as above.
        unsafe { ShowWindow(window, SW_MAXIMIZE) };
    }
}

/// Where `frame` in the work area `from` goes in `to`: as far along the
/// room it leaves there as it was here, whole in it. Its left, top, width
/// and height.
fn across(from: RECT, to: RECT, frame: RECT) -> [i32; 4] {
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let along = |at: i32, from: (i32, i32), to: (i32, i32), side: i32| {
        let room = (from.1 - from.0 - side).max(1);
        let share = f64::from((at - from.0).clamp(0, room)) / f64::from(room);
        to.0 + (f64::from((to.1 - to.0 - side).max(0)) * share).round() as i32
    };
    let x = along(
        frame.left,
        (from.left, from.right),
        (to.left, to.right),
        width,
    );
    let y = along(
        frame.top,
        (from.top, from.bottom),
        (to.top, to.bottom),
        height,
    );
    fitted(to, [x, y], width, height)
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
    fn a_window_goes_to_the_same_part_of_the_other_monitor() {
        let area = |left: i32, top: i32, width: i32, height: i32| RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        let (one, two) = (area(0, 0, 1920, 1040), area(-2560, 100, 2560, 1400));
        // From its corner to the corner, from the far one to the far one.
        assert_eq!(
            across(one, two, area(0, 0, 640, 360)),
            [-2560, 100, 640, 360]
        );
        assert_eq!(
            across(one, two, area(1280, 680, 640, 360)),
            [-640, 1140, 640, 360]
        );
        // Larger than the other, it's shrunk to it.
        assert_eq!(
            across(two, one, area(-2560, 100, 2560, 1400)),
            [0, 0, 1920, 1040]
        );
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
