//! The window over its whole monitor and back on Windows, in one jump each
//! way, for what grows over the screen from its place in the window
//! (the kit's `flight`).
//!
//! winit gives a maximized window without the desktop's frame only the room
//! the taskbar leaves, even full screen, so it was restored first and grew
//! from there: here it takes the monitor as it is, and gets its place back
//! after. Whichever its size was, Windows shows the window's last frame at
//! the new size's corner until the next comes: a still picture of the
//! monitor covers that for those few frames.

use std::cell::{Cell, RefCell};

use backcord_iced::ScreenPlace;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::{
        Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute},
        Gdi::{
            BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC,
            DeleteObject, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetClientRect,
        GetWindowDisplayAffinity, GetWindowLongW, GetWindowPlacement, IsIconic, IsZoomed,
        KillTimer, RegisterClassW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOZORDER, SetTimer, SetWindowLongW, SetWindowPlacement, SetWindowPos, ShowWindow,
        ULW_OPAQUE, UpdateLayeredWindow, WINDOWPLACEMENT, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZE,
        WS_POPUP,
    },
};

/// The longest the still picture stays, should no frame lift it, in
/// milliseconds.
const LONGEST: u32 = 400;

thread_local! {
    /// The places maximized windows go back to. The window's thread's alone,
    /// as all that's here.
    static KEPT: RefCell<Vec<(HWND, WINDOWPLACEMENT)>> = const { RefCell::new(Vec::new()) };
    /// The window showing the still picture.
    static CURTAIN: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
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
/// corner, as a maximized one is: its last frame stays where it was, and
/// taking the picture would only hold up the next.
pub fn cover(window: HWND, softly: bool) {
    let stays = place(window).is_some_and(|place| place.at == [0, 0]);
    if softly && !stays {
        draw_curtain(window);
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

/// Just before winit takes `window` out of full screen.
pub fn leave(window: HWND, softly: bool) {
    if softly {
        draw_curtain(window);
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

/// A frame at the new size was shown: the still picture goes.
pub fn lift() {
    let curtain = CURTAIN.replace(std::ptr::null_mut());
    if !curtain.is_null() {
        // SAFETY: made by this thread, and destroyed once.
        unsafe {
            KillTimer(curtain, 1);
            DestroyWindow(curtain);
        }
    }
}

/// No frame came to lift it.
unsafe extern "system" fn expired(_window: HWND, _message: u32, _timer: usize, _time: u32) {
    lift();
}

/// Covers `window`'s monitor with a picture of what it shows, which lets
/// clicks through. The picture is only ever shown back, and let go of with
/// it. None where BACKCORD is left out of captures: it would be left out of
/// this one too.
fn draw_curtain(window: HWND) {
    lift();
    let mut affinity = 0;
    // SAFETY: only writes the number passed.
    if unsafe { GetWindowDisplayAffinity(window, &mut affinity) } != 0 && affinity != 0 {
        return;
    }
    let Some(screen) = monitor(window) else {
        return;
    };
    let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
    // SAFETY: every handle made is checked by the calls it's passed to, which
    // fail on a null one, and let go of here, but for the window, kept to be
    // destroyed by [`lift`]. The class's name lives as long as the program.
    unsafe {
        let name = windows_sys::w!("backcord-curtain");
        let instance = GetModuleHandleW(std::ptr::null());
        // Registered already, it fails, and the class is there.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: instance,
            lpszClassName: name,
            ..std::mem::zeroed()
        });
        let desktop = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(desktop);
        let bitmap = CreateCompatibleBitmap(desktop, width, height);
        let before = SelectObject(memory, bitmap);
        let copied = BitBlt(
            memory,
            0,
            0,
            width,
            height,
            desktop,
            screen.left,
            screen.top,
            SRCCOPY,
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
                screen.left,
                screen.top,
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
                x: screen.left,
                y: screen.top,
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
                std::ptr::null(),
                ULW_OPAQUE,
            ) != 0;
            if drawn && SetTimer(curtain, 1, LONGEST, Some(expired)) != 0 {
                CURTAIN.set(curtain);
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
