//! The window over its whole monitor and back on Windows, in one jump each
//! way, for what grows over the screen from its place in the window
//! (the kit's `flight`).
//!
//! winit gives a maximized window without the desktop's frame only the room
//! the taskbar leaves, even full screen, so it was restored first and grew
//! from there: here it takes the monitor as it is, and gets its place back
//! after. Whichever its size was, Windows shows the window's last frame at
//! the new size's corner until the next comes: a still picture of the
//! monitor covers that for those few frames. What was around the window, the
//! desktop, would go and come back in one frame with it: so the picture
//! fades out, once Windows shows the window at its new size. While Stream
//! Proof hides the chats, captures leave the picture out: it may show them as
//! they were a moment before.
//!
//! The same picture has the windows beside the main one come and go softly:
//! it covers a window's place just before it shows, or closes, and fades out
//! over it ([`comes`], [`goes`]).

use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use backcord_iced::ScreenPlace;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{
        Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute},
        Gdi::{
            AC_SRC_OVER, BLENDFUNCTION, BitBlt, ClientToScreen, CombineRgn, CreateCompatibleBitmap,
            CreateCompatibleDC, CreateRectRgn, CreateRoundRectRgn, DeleteDC, DeleteObject, GetDC,
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, RGN_DIFF,
            ReleaseDC, SRCCOPY, SelectObject, SetWindowRgn,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetClientRect,
        GetWindowDisplayAffinity, GetWindowLongW, GetWindowPlacement, GetWindowRect, IsIconic,
        IsZoomed, KillTimer, PostMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOZORDER, SetTimer, SetWindowDisplayAffinity, SetWindowLongW,
        SetWindowPlacement, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
        WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOWPLACEMENT, WM_APP, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZE,
        WS_POPUP,
    },
};

/// The longest the still picture stays, should no frame lift it, in
/// milliseconds: as long as a part of the move waits (`flight::LATE`).
const LONGEST: u32 = 900;
/// How long it takes to fade out.
const FADE: Duration = Duration::from_millis(160);
/// How many times Windows puts the screen together before it begins to: the
/// frame handed over last is on it by then.
const SETTLED: usize = 2;
/// How round Windows 11 draws a window's corners, at most, in pixels at 200%.
const CORNER: i32 = 16;
/// How far around a window its shadow reaches, in pixels at 200%.
const SHADOW: i32 = 80;
/// To the still picture: the window's own place shows the window from now on.
const OPENS: u32 = WM_APP + 1;
/// To the still picture: it has faded out.
const FADED: u32 = WM_APP + 2;

/// A still picture on the screen, and the part of it the window draws itself
/// once it's there.
#[derive(Clone, Copy)]
struct Still {
    window: HWND,
    hole: Option<RECT>,
}

thread_local! {
    /// The places maximized windows go back to. The window's thread's alone,
    /// as all that's here.
    static KEPT: RefCell<Vec<(HWND, WINDOWPLACEMENT)>> = const { RefCell::new(Vec::new()) };
    /// The window showing the still picture.
    static CURTAIN: Cell<Option<Still>> = const { Cell::new(None) };
    /// The one fading out.
    static FADING: Cell<Option<Still>> = const { Cell::new(None) };
    /// The chats hide: captures leave the still picture out.
    static HIDES: Cell<bool> = const { Cell::new(false) };
    /// App Lock shuts BACKCORD: there's no still picture.
    static SHUT: Cell<bool> = const { Cell::new(false) };
}

/// App Lock shuts BACKCORD, or was opened. A still picture there already shows
/// what the lock covers, so it goes at once, and none is made until it's open:
/// the window's last frame before the lock would be in it.
pub fn shut(shut: bool) {
    SHUT.set(shut);
    if shut {
        for there in [&CURTAIN, &FADING] {
            drop_still(there.take());
        }
    }
}

/// The chats hide from here on, or no longer do. A still picture there already
/// may show them: captures leave it out at once, also as it fades, or it goes.
pub fn hide(hidden: bool) {
    HIDES.set(hidden);
    if !hidden {
        return;
    }
    for there in [&CURTAIN, &FADING] {
        if there.get().is_some_and(|still| !left_out(still.window)) {
            drop_still(there.take());
        }
    }
}

/// Has captures leave `still` out; whether they do. One that already is stays
/// so.
fn left_out(still: HWND) -> bool {
    let mut affinity = WDA_NONE;
    // SAFETY: a window of this thread's; only the number passed is written.
    unsafe {
        SetWindowDisplayAffinity(still, WDA_EXCLUDEFROMCAPTURE) != 0
            && GetWindowDisplayAffinity(still, &mut affinity) != 0
            && affinity != WDA_NONE
    }
}

/// The rectangle of the monitor `window` is on.
fn monitor(window: HWND) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: only reads which monitor the window is on and where that is,
    // into a MONITORINFO with its size set, as the call asks.
    let read = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    };
    (read != 0).then_some(info.rcMonitor)
}

/// Where what `window` draws is on its monitor, in pixels.
pub fn place(window: HWND) -> Option<ScreenPlace> {
    let screen = monitor(window)?;
    let (mut client, mut corner) = (RECT::default(), POINT::default());
    // SAFETY: these only read the window's state and place, into what's
    // passed.
    let read = unsafe {
        IsIconic(window) == 0
            && GetClientRect(window, &mut client) != 0
            && ClientToScreen(window, &mut corner) != 0
    };
    read.then(|| ScreenPlace {
        at: [corner.x - screen.left, corner.y - screen.top],
        client: [client.right, client.bottom],
        screen: [screen.right - screen.left, screen.bottom - screen.top],
    })
}

/// Just before winit puts `window` full screen: a maximized one takes the
/// whole monitor now, without being restored first. `softly`, the still
/// picture covers it all until [`lift`], but for a window at the monitor's
/// corner, as a maximized one is: its last frame stays where it was, so only
/// what's beside it, the taskbar, is covered.
pub fn cover(window: HWND, softly: bool) {
    if softly && let (Some(screen), Some(place)) = (monitor(window), place(window)) {
        let (area, hole) = covered(screen, &place);
        if let Some(area) = area {
            draw_curtain(window, area, hole);
        }
    }
    // SAFETY: only reads the window's state.
    if unsafe { IsZoomed(window) } == 0 {
        return;
    }
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: only writes the placement passed, its length set.
    if unsafe { GetWindowPlacement(window, &mut placement) } == 0 {
        return;
    }
    let Some(screen) = monitor(window) else {
        return;
    };
    KEPT.with_borrow_mut(|kept| {
        kept.retain(|(of, _)| *of != window);
        kept.push((window, placement));
    });
    // SAFETY: the window is this thread's; it's told it's no longer
    // maximized and given its monitor's rectangle, and hears of both as of
    // any change of its size.
    unsafe {
        let style = GetWindowLongW(window, GWL_STYLE);
        SetWindowLongW(window, GWL_STYLE, style & !(WS_MAXIMIZE as i32));
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            screen.left,
            screen.top,
            screen.right - screen.left,
            screen.bottom - screen.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// What the still picture covers of `screen` as a window at `place` takes it,
/// if anything, and the part of that the window goes on drawing itself.
fn covered(screen: RECT, place: &ScreenPlace) -> (Option<RECT>, Option<RECT>) {
    let left = screen.left + place.at[0];
    let top = screen.top + place.at[1];
    let client = RECT {
        left,
        top,
        right: left + place.client[0],
        bottom: top + place.client[1],
    };
    if place.at != [0, 0] {
        return (Some(screen), Some(client));
    }
    let (beside, below) = (client.right < screen.right, client.bottom < screen.bottom);
    let area = match (beside, below) {
        (false, false) => None,
        (false, true) => Some(RECT {
            top: client.bottom,
            ..screen
        }),
        (true, false) => Some(RECT {
            left: client.right,
            ..screen
        }),
        (true, true) => return (Some(screen), Some(client)),
    };
    (area, None)
}

/// Just before winit takes `window` out of full screen.
pub fn leave(window: HWND, softly: bool) {
    if softly && let Some(screen) = monitor(window) {
        draw_curtain(window, screen, None);
    }
}

/// Once winit has: one maximized before is again, at once, with the place
/// it's restored to.
pub fn uncover(window: HWND) {
    let kept = KEPT.with_borrow_mut(|kept| {
        let at = kept.iter().position(|(of, _)| *of == window)?;
        Some(kept.swap_remove(at).1)
    });
    if let Some(placement) = kept {
        still(window, true);
        // SAFETY: the window is this thread's; the placement is as Windows
        // gave it.
        unsafe { SetWindowPlacement(window, &placement) };
        still(window, false);
    }
}

/// Just before `window`, hidden till now, shows: a picture of what's in its
/// place covers it until [`lift`], and Windows' own animation of a window
/// opening is left out until [`came`].
pub fn comes(window: HWND) {
    if let Some(area) = around(window) {
        draw_curtain(window, area, None);
    }
    still(window, true);
}

/// The window that came shows: Windows animates it again.
pub fn came(window: HWND) {
    still(window, false);
}

/// Just before `window` closes: a picture of it covers its place until
/// [`lift`].
pub fn goes(window: HWND) {
    if let Some(area) = around(window) {
        draw_curtain(window, area, None);
        still(window, true);
    }
}

/// Where `window` is on the screen, its shadow with it; none minimized.
fn around(window: HWND) -> Option<RECT> {
    let mut frame = RECT::default();
    // SAFETY: these only read the window's state and place, into what's
    // passed.
    let read = unsafe { IsIconic(window) == 0 && GetWindowRect(window, &mut frame) != 0 };
    read.then(|| shadowed(frame))
}

fn shadowed(frame: RECT) -> RECT {
    RECT {
        left: frame.left - SHADOW,
        top: frame.top - SHADOW,
        right: frame.right + SHADOW,
        bottom: frame.bottom + SHADOW,
    }
}

/// Whether Windows leaves out its own animation of `window`'s changes.
fn still(window: HWND, still: bool) {
    let still = i32::from(still);
    // SAFETY: the attribute is read from the BOOL passed, of its size.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const still).cast(),
            std::mem::size_of_val(&still) as u32,
        );
    }
}

/// A frame at the new size was handed over: the still picture fades out, once
/// that frame is on the screen. Whether there was one.
pub fn lift() -> bool {
    let Some(still) = CURTAIN.take() else {
        return false;
    };
    // SAFETY: the timer is this window's, set by this thread.
    unsafe { KillTimer(still.window, 1) };
    drop_still(FADING.replace(Some(still)));
    // Handles are only numbers: a window gone meanwhile makes the calls fail.
    let window = still.window as usize;
    let fades = std::thread::Builder::new()
        .name("full-screen-fade".into())
        .spawn(move || fade(window as HWND));
    if fades.is_err() {
        drop_still(FADING.take());
    }
    true
}

/// Fades `still` out, on a thread of its own: a timer of the window's thread
/// would wait while that one draws.
fn fade(still: HWND) {
    let settles = || {
        // SAFETY: only waits for Windows to put the screen together.
        if unsafe { DwmFlush() } < 0 {
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    for _ in 0..SETTLED {
        settles();
    }
    // SAFETY: posting takes any handle, and fails on one gone.
    unsafe { PostMessageW(still, OPENS, 0, 0) };
    let since = Instant::now();
    loop {
        let left = left(since.elapsed());
        // SAFETY: only the opacity is given, read from what's passed; the
        // call takes any thread of the program, and fails on a window gone.
        let drawn = unsafe {
            UpdateLayeredWindow(
                still,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                &opacity(left),
                ULW_ALPHA,
            )
        };
        if left == 0 || drawn == 0 {
            break;
        }
        settles();
    }
    // SAFETY: as above.
    unsafe { PostMessageW(still, FADED, 0, 0) };
}

/// How opaque the still picture is `after` it began to fade, eased out.
fn left(after: Duration) -> u8 {
    let done = (after.as_secs_f32() / FADE.as_secs_f32()).min(1.0);
    ((1.0 - done).powi(2) * 255.0).round() as u8
}

fn opacity(of: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: of,
        AlphaFormat: 0,
    }
}

/// The still picture goes at once.
fn drop_still(still: Option<Still>) {
    if let Some(still) = still {
        // SAFETY: made by this thread, and destroyed once: it's in no cell
        // any more.
        unsafe { DestroyWindow(still.window) };
    }
}

/// No frame came to lift it.
unsafe extern "system" fn expired(_window: HWND, _message: u32, _timer: usize, _time: u32) {
    lift();
}

/// What the still picture is told, on the window's thread.
unsafe extern "system" fn hears(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    let fading = FADING.get().filter(|still| still.window == window);
    match (message, fading) {
        (OPENS, Some(still)) => {
            if let Some(hole) = still.hole {
                open(window, hole);
            }
            0
        }
        (FADED, Some(_)) => {
            drop_still(FADING.take());
            0
        }
        // SAFETY: what Windows passed, handed on as it was.
        _ => unsafe { DefWindowProcW(window, message, wide, long) },
    }
}

/// Leaves `hole`, on the screen, out of the still picture `window`: what's
/// under it moves already, and would show twice. The corners Windows rounds
/// stay in the picture.
fn open(window: HWND, hole: RECT) {
    let mut corner = POINT::default();
    let mut size = RECT::default();
    // SAFETY: the window is this thread's. The regions made are let go of
    // here, but the one Windows takes, which is its own from then on.
    unsafe {
        if ClientToScreen(window, &mut corner) == 0 || GetClientRect(window, &mut size) == 0 {
            return;
        }
        let all = CreateRectRgn(0, 0, size.right, size.bottom);
        let within = CreateRoundRectRgn(
            hole.left - corner.x,
            hole.top - corner.y,
            hole.right - corner.x + 1,
            hole.bottom - corner.y + 1,
            CORNER * 2,
            CORNER * 2,
        );
        CombineRgn(all, all, within, RGN_DIFF);
        DeleteObject(within);
        if SetWindowRgn(window, all, 1) == 0 {
            DeleteObject(all);
        }
    }
}

/// Covers `area` of the screen with a picture of what it shows, which lets
/// clicks through; `hole` of it opens as it's lifted. The picture is only ever shown back, and let go of with
/// it. None where BACKCORD is left out of captures: it would be left out of
/// this one too.
fn draw_curtain(window: HWND, area: RECT, hole: Option<RECT>) {
    // One there already stays until this one is over it: it's in the picture
    // as the person sees it.
    let before = [CURTAIN.take(), FADING.take()];
    if !SHUT.get() {
        draw_still(window, area, hole);
    }
    before.into_iter().for_each(drop_still);
}

fn draw_still(window: HWND, area: RECT, hole: Option<RECT>) {
    let mut affinity = 0;
    // SAFETY: only writes the number passed.
    if unsafe { GetWindowDisplayAffinity(window, &mut affinity) } != 0 && affinity != 0 {
        return;
    }
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    // SAFETY: every handle made is checked by the calls it's passed to, which
    // fail on a null one, and let go of here, but for the window, kept to be
    // destroyed by [`drop_still`]. The class's name lives as long as the program.
    unsafe {
        let name = windows_sys::w!("backcord-curtain");
        let instance = GetModuleHandleW(std::ptr::null());
        // Registered already, it fails, and the class is there.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hears),
            hInstance: instance,
            lpszClassName: name,
            ..std::mem::zeroed()
        });
        let desktop = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(desktop);
        let bitmap = CreateCompatibleBitmap(desktop, width, height);
        let before = SelectObject(memory, bitmap);
        let copied = BitBlt(
            memory, 0, 0, width, height, desktop, area.left, area.top, SRCCOPY,
        ) != 0;
        let curtain = if copied {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                name,
                std::ptr::null(),
                WS_POPUP,
                area.left,
                area.top,
                width,
                height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        } else {
            std::ptr::null_mut()
        };
        if !curtain.is_null() {
            let to = POINT {
                x: area.left,
                y: area.top,
            };
            let from = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: width,
                cy: height,
            };
            // Its picture is given before it shows, so it's never empty.
            let drawn = UpdateLayeredWindow(
                curtain,
                desktop,
                &to,
                &size,
                memory,
                &from,
                0,
                &opacity(255),
                ULW_ALPHA,
            ) != 0;
            let safe = !HIDES.get() || left_out(curtain);
            if drawn && safe && SetTimer(curtain, 1, LONGEST, Some(expired)) != 0 {
                CURTAIN.set(Some(Still {
                    window: curtain,
                    hole,
                }));
                ShowWindow(curtain, SW_SHOWNOACTIVATE);
                // On the screen before anything under it changes.
                DwmFlush();
            } else {
                DestroyWindow(curtain);
            }
        }
        SelectObject(memory, before);
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), desktop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 100,
        top: 0,
        right: 3540,
        bottom: 1440,
    };

    fn sides(area: RECT) -> [i32; 4] {
        [area.left, area.top, area.right, area.bottom]
    }

    /// A window in the middle of the desktop: all of it is covered, and the
    /// window's own place opens first. A maximized one: the taskbar alone.
    #[test]
    fn what_was_around_the_window_is_covered() {
        let place = |at, client| ScreenPlace {
            at,
            client,
            screen: [3440, 1440],
        };
        let (area, hole) = covered(SCREEN, &place([1415, 150], [1409, 1216]));
        assert_eq!(area.map(sides), Some(sides(SCREEN)));
        assert_eq!(hole.map(sides), Some([1515, 150, 2924, 1366]));
        let (area, hole) = covered(SCREEN, &place([0, 0], [3440, 1347]));
        assert_eq!(area.map(sides), Some([100, 1347, 3540, 1440]));
        assert!(hole.is_none());
        let (area, _) = covered(SCREEN, &place([0, 0], [3440, 1440]));
        assert!(area.is_none(), "it has the screen already");
    }

    /// A window in a still picture's place, never shown.
    fn made() -> Option<Still> {
        // SAFETY: a window of a class Windows has, of this thread's.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                8,
                8,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        Some(Still { window, hole: None })
    }

    /// There or fading as App Lock shuts, it goes, and a window that closes
    /// for the lock leaves none.
    #[test]
    fn no_still_picture_outlives_app_lock() {
        CURTAIN.set(made());
        FADING.set(made());
        shut(true);
        assert!(CURTAIN.get().is_none() && FADING.get().is_none());
        let closes = made();
        goes(closes.expect("a window").window);
        assert!(CURTAIN.get().is_none());
        drop_still(closes);
        shut(false);
    }

    /// Made before the chats hid, and there or fading as they do: captures
    /// leave each out, or it goes.
    #[test]
    fn captures_never_show_a_still_picture_once_the_chats_hide() {
        CURTAIN.set(made());
        FADING.set(made());
        hide(true);
        for there in [&CURTAIN, &FADING] {
            if let Some(still) = there.get() {
                assert!(left_out(still.window));
            }
        }
        hide(false);
        for there in [&CURTAIN, &FADING] {
            drop_still(there.take());
        }
    }

    #[test]
    fn a_windows_place_is_covered_with_its_shadow() {
        let area = sides(shadowed(SCREEN));
        assert_eq!(area, [20, -80, 3620, 1520]);
    }

    #[test]
    fn it_fades_all_the_way_out() {
        assert_eq!(left(Duration::ZERO), 255);
        assert!(left(FADE / 2) < 128);
        assert_eq!(left(FADE), 0);
        assert_eq!(left(FADE * 9), 0);
    }
}
