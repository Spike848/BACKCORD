//! The hunt for flicker: a window going full screen, maximized, minimized and
//! back, its place filmed, and every frame looked at. A frame that's black,
//! that has nothing of the window, or where the window isn't between where it
//! was and where it goes, is a flicker. What's looked for is tested anywhere, on
//! frames made up; the film itself is Windows' alone, and only while nobody is
//! at the PC (`docs/windows-beta.md`).
//!
//! The window is one of its own, in one colour over a backdrop in another, so
//! nothing of the person's desktop is filmed. It goes through what BACKCORD's
//! own windows do (`full_screen.rs`, `window_minimize.rs`), but Windows' plain
//! drawing fills it, not the graphics card.

/// The colours of the window and of what's behind it, red first.
const WINDOW: [u8; 3] = [230, 60, 160];
const BEHIND: [u8; 3] = [40, 150, 120];
/// How far from its colour a pixel still is of it.
const NEAR: u8 = 12;
/// The most of a frame that may be black or white, in thousandths: the
/// pointer, and the shadow round the window.
const BLANK: usize = 20;
/// How far the window's side may go back, or past its end, in pixels filmed.
const SLACK: usize = 2;

/// A picture of the place, smaller than it is.
struct Frame {
    /// When it was filmed, in milliseconds.
    at: u128,
    width: usize,
    pixels: Vec<[u8; 3]>,
}

/// What the window does while it's filmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    /// It's there all along.
    Stays,
    /// It's minimized: once gone, it stays gone.
    Leaves,
    /// It comes back: once there, it stays.
    Comes,
}

fn near(pixel: [u8; 3], colour: [u8; 3]) -> bool {
    pixel
        .iter()
        .zip(colour)
        .all(|(one, other)| one.abs_diff(other) <= NEAR)
}

impl Frame {
    /// How much of it is of that colour, in thousandths.
    fn share(&self, colour: [u8; 3]) -> usize {
        let of = self.pixels.iter().filter(|pixel| near(**pixel, colour));
        of.count() * 1000 / self.pixels.len().max(1)
    }

    /// Where the window is in it: left, top, right and bottom.
    fn window(&self) -> Option<[usize; 4]> {
        let mut found: Option<[usize; 4]> = None;
        for (at, pixel) in self.pixels.iter().enumerate() {
            if near(*pixel, WINDOW) {
                let (x, y) = (at % self.width, at / self.width);
                let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
                found = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
            }
        }
        found
    }
}

/// Each frame that flickers, in words.
fn flickers(frames: &[Frame], does: Does) -> Vec<String> {
    let places: Vec<_> = frames.iter().map(Frame::window).collect();
    let mut found = Vec::new();
    for (frame, place) in frames.iter().zip(&places) {
        let mut says = |what: String| found.push(format!("at {} ms: {what}", frame.at));
        for (name, colour) in [("black", [0; 3]), ("white", [255; 3])] {
            let share = frame.share(colour);
            if share > BLANK {
                says(format!("{} % of it is {name}", share / 10));
            }
        }
        if does == Does::Stays && place.is_none() {
            says("nothing of the window shows".to_owned());
        }
    }
    let there: Vec<usize> = (0..places.len())
        .filter(|at| places[*at].is_some())
        .collect();
    let (Some(first), Some(last)) = (there.first().copied(), there.last().copied()) else {
        found.push("the window never shows".to_owned());
        return found;
    };
    if does == Does::Leaves && last + 1 == frames.len() {
        found.push("the window never leaves".to_owned());
    }
    if does != Does::Stays {
        if does == Does::Comes && last + 1 != frames.len() {
            found.push("the window is gone again".to_owned());
        }
        // Gone for a moment in between.
        for at in (first..last).filter(|at| places[*at].is_none()) {
            found.push(format!("at {} ms: the window is gone", frames[at].at));
        }
    }
    // Each side goes one way, from where it was to where it ends.
    let (Some(from), Some(to)) = (places[first], places[last]) else {
        return found;
    };
    let mut before = from;
    for at in there {
        let Some(now) = places[at] else { continue };
        for (side, name) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
            let (low, high) = if from[side] <= to[side] {
                (before[side], to[side])
            } else {
                (to[side], before[side])
            };
            if now[side] + SLACK < low || now[side] > high + SLACK {
                found.push(format!(
                    "at {} ms: its {name} side jumps to {}, from {} on its way to {}",
                    frames[at].at, now[side], before[side], to[side]
                ));
            }
        }
        before = now;
    }
    found
}

/// A frame made up: the window at `place`, or none, before `behind`.
fn made_up(at: u128, place: Option<[usize; 4]>, behind: [u8; 3]) -> Frame {
    const WIDTH: usize = 40;
    let pixels = (0..WIDTH * 30).map(|at| {
        let (x, y) = (at % WIDTH, at / WIDTH);
        let within = place.is_some_and(|[left, top, right, bottom]| {
            (left..=right).contains(&x) && (top..=bottom).contains(&y)
        });
        if within { WINDOW } else { behind }
    });
    Frame {
        at,
        width: WIDTH,
        pixels: pixels.collect(),
    }
}

fn film(places: &[Option<[usize; 4]>]) -> Vec<Frame> {
    let frames = places.iter().zip(0..);
    frames
        .map(|(place, at)| made_up(at, *place, BEHIND))
        .collect()
}

const SMALL: Option<[usize; 4]> = Some([10, 8, 29, 20]);
const HALF: Option<[usize; 4]> = Some([5, 4, 34, 25]);
const WHOLE: Option<[usize; 4]> = Some([0, 0, 39, 29]);

#[test]
fn a_window_that_grows_and_shrinks_one_way_does_not_flicker() {
    for places in [
        [SMALL, SMALL, HALF, WHOLE, WHOLE],
        [WHOLE, HALF, HALF, SMALL, SMALL],
        // In one jump, which the call's own move covers.
        [SMALL, SMALL, WHOLE, WHOLE, WHOLE],
    ] {
        assert_eq!(flickers(&film(&places), Does::Stays), [""; 0]);
    }
    let leaves = film(&[WHOLE, HALF, SMALL, None, None]);
    assert_eq!(flickers(&leaves, Does::Leaves), [""; 0]);
    let comes = film(&[None, None, SMALL, HALF, WHOLE]);
    assert_eq!(flickers(&comes, Does::Comes), [""; 0]);
}

#[test]
fn a_black_or_a_white_frame_is_a_flicker() {
    for blank in [[0; 3], [255; 3]] {
        let mut frames = film(&[SMALL, SMALL, WHOLE]);
        frames[1] = made_up(1, SMALL, blank);
        let found = flickers(&frames, Does::Stays);
        assert!(
            matches!(&found[..], [one] if one.starts_with("at 1 ms")),
            "{found:?}"
        );
    }
}

#[test]
fn a_window_gone_for_a_frame_is_a_flicker() {
    let found = flickers(&film(&[SMALL, None, WHOLE]), Does::Stays);
    assert_eq!(found, ["at 1 ms: nothing of the window shows"]);
    let leaves = film(&[WHOLE, None, HALF, None]);
    assert_eq!(
        flickers(&leaves, Does::Leaves),
        ["at 1 ms: the window is gone"]
    );
    let comes = film(&[None, HALF, None, WHOLE]);
    assert_eq!(
        flickers(&comes, Does::Comes),
        ["at 2 ms: the window is gone"]
    );
    assert_eq!(
        flickers(&film(&[None, WHOLE, None]), Does::Comes),
        ["the window is gone again"]
    );
    assert_eq!(
        flickers(&film(&[None, None]), Does::Comes),
        ["the window never shows"]
    );
    assert_eq!(
        flickers(&film(&[WHOLE, HALF]), Does::Leaves),
        ["the window never leaves"]
    );
}

#[test]
fn a_window_that_goes_back_or_past_its_end_is_a_flicker() {
    let back = flickers(&film(&[SMALL, HALF, SMALL, WHOLE]), Does::Stays);
    assert_eq!(back.len(), 4, "each side: {back:?}");
    assert!(back.iter().all(|one| one.starts_with("at 2 ms")));
    let corner = Some([0, 0, 19, 12]);
    let past = flickers(&film(&[SMALL, corner, SMALL]), Does::Stays);
    assert!(
        past.iter().any(|one| one.starts_with("at 1 ms")),
        "{past:?}"
    );
}

/// The film itself.
#[cfg(windows)]
mod filmed {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use windows_sys::Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, CreateCompatibleBitmap,
                CreateCompatibleDC, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject,
                GetDC, GetDIBits, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
                MonitorFromWindow, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow,
                ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME, SHQueryUserNotificationState},
            WindowsAndMessaging::{
                CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, GWL_STYLE, GetWindowLongW, MSG, PM_REMOVE, PeekMessageW,
                RegisterClassW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
                SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage, WM_NCCALCSIZE, WM_SIZE,
                WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
                WS_VISIBLE,
            },
        },
    };

    use super::{BEHIND, Does, Frame, WINDOW, flickers};
    use crate::{full_screen, window_minimize};

    /// Set by whoever runs it, while the person is away.
    const ASKED: &str = "BACKCORD_FLICKER_HUNT";
    /// How long nobody used the mouse or the keyboard, in milliseconds.
    const AWAY: u32 = 10 * 60 * 1000;
    /// How many pixels of the screen one filmed stands for, each way.
    const SMALLER: i32 = 8;
    /// How long is filmed before each move, and from it on.
    const BEFORE: Duration = Duration::from_millis(150);
    const AFTER: Duration = Duration::from_millis(1200);
    /// The longest between two frames for the film to be worth looking at.
    const GAP: u128 = 60;
    /// How many times it goes through all of it.
    const ROUNDS: usize = 5;

    /// When the mouse or the keyboard was last used, and how long ago.
    fn input() -> (u32, u32) {
        let mut last = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: only writes the structure passed, its size set.
        let (read, now) = unsafe { (GetLastInputInfo(&mut last), GetTickCount()) };
        assert_ne!(read, 0, "whether somebody is here can't be told");
        (last.dwTime, now.wrapping_sub(last.dwTime))
    }

    /// Nothing opens unless it was asked for, nobody is here, and nothing has
    /// the whole screen: a game, a film, a presentation or the lock.
    fn only_while_away() -> u32 {
        assert!(
            std::env::var_os(ASKED).is_some_and(|asked| asked == "1"),
            "it opens windows over the screen: set {ASKED}=1 to run it while nobody uses the PC"
        );
        let (last, ago) = input();
        assert!(ago >= AWAY, "somebody used this PC {} s ago", ago / 1000);
        let mut state = 0;
        // SAFETY: only writes the number passed.
        let read = unsafe { SHQueryUserNotificationState(&mut state) };
        assert!(
            read >= 0 && matches!(state, QUNS_ACCEPTS_NOTIFICATIONS | QUNS_QUIET_TIME),
            "the screen is locked, or something has all of it ({state})"
        );
        last
    }

    fn colour([red, green, blue]: [u8; 3]) -> COLORREF {
        u32::from(red) | u32::from(green) << 8 | u32::from(blue) << 16
    }

    /// Without a frame, as BACKCORD's, and drawn by the time its size changed.
    unsafe extern "system" fn hears(
        window: HWND,
        message: u32,
        wide: WPARAM,
        long: LPARAM,
    ) -> LRESULT {
        if message == WM_NCCALCSIZE && wide != 0 {
            return 0;
        }
        // SAFETY: the message as Windows sent it, and a window of this thread's
        // drawn in its class's colour.
        unsafe {
            let done = DefWindowProcW(window, message, wide, long);
            if message == WM_SIZE {
                RedrawWindow(
                    window,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
                );
            }
            done
        }
    }

    /// A window all in one colour over all that's there, closed as it's let
    /// go of. One without a frame's style has no button on the taskbar.
    struct Plain(HWND);

    impl Plain {
        fn open(name: *const u16, of: [u8; 3], style: u32, at: RECT) -> Self {
            let tool = if style == WS_POPUP {
                WS_EX_TOOLWINDOW
            } else {
                0
            };
            // SAFETY: the class and the window are this thread's, the names
            // live as long as the program, and the brush as long as the class.
            let window = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                RegisterClassW(&WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(hears),
                    hInstance: instance,
                    hbrBackground: CreateSolidBrush(colour(of)),
                    lpszClassName: name,
                    ..std::mem::zeroed()
                });
                CreateWindowExW(
                    WS_EX_TOPMOST | tool,
                    name,
                    std::ptr::null(),
                    style,
                    at.left,
                    at.top,
                    at.right - at.left,
                    at.bottom - at.top,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                )
            };
            assert!(!window.is_null(), "no window");
            // SAFETY: the window just made.
            unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
            Self(window)
        }
    }

    impl Drop for Plain {
        fn drop(&mut self) {
            // SAFETY: this thread's, and destroyed once.
            unsafe { DestroyWindow(self.0) };
        }
    }

    /// Takes in what the windows of this thread are told, for `time`.
    fn runs(time: Duration) {
        let since = Instant::now();
        while since.elapsed() < time {
            // SAFETY: only this thread's messages, into the structure passed.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Films `area` of the screen, a picture each time Windows puts it
    /// together, until `over`.
    fn film(area: RECT, over: &AtomicBool) -> Vec<Frame> {
        let (wide, high) = (area.right - area.left, area.bottom - area.top);
        let (width, height) = (wide / SMALLER, high / SMALLER);
        let mut frames = Vec::new();
        let since = Instant::now();
        // SAFETY: the handles are made, used and let go of here; the rows are
        // written into a buffer of the size the header says.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // From the top.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            SetStretchBltMode(memory, COLORONCOLOR);
            while !over.load(Ordering::Relaxed) {
                DwmFlush();
                let at = since.elapsed().as_millis();
                let before = SelectObject(memory, bitmap);
                let copied = StretchBlt(
                    memory, 0, 0, width, height, screen, area.left, area.top, wide, high, SRCCOPY,
                );
                SelectObject(memory, before);
                let mut rows = vec![[0_u8; 4]; (width * height) as usize];
                let read = GetDIBits(
                    memory,
                    bitmap,
                    0,
                    height as u32,
                    rows.as_mut_ptr().cast(),
                    &mut info,
                    DIB_RGB_COLORS,
                );
                if copied != 0 && read == height {
                    frames.push(Frame {
                        at,
                        width: width as usize,
                        pixels: rows.iter().map(|[b, g, r, _]| [*r, *g, *b]).collect(),
                    });
                }
            }
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        frames
    }

    /// Films `area` while `moves` does its part, and says what flickered.
    fn watch(name: &str, area: RECT, does: Does, moves: impl FnOnce()) -> Vec<String> {
        let over = Arc::new(AtomicBool::new(false));
        let films = {
            let over = over.clone();
            std::thread::spawn(move || film(area, &over))
        };
        runs(BEFORE);
        moves();
        runs(AFTER);
        over.store(true, Ordering::Relaxed);
        let frames = films.join().expect("the film");
        let gaps = frames.windows(2).map(|two| two[1].at - two[0].at);
        let gap = gaps.max().unwrap_or(u128::MAX);
        println!("{name}: {} frames, {gap} ms apart at most", frames.len());
        let mut found = flickers(&frames, does);
        if gap > GAP {
            found.push(format!(
                "{gap} ms weren't filmed: something else kept the PC busy"
            ));
        }
        found.iter().map(|what| format!("{name}, {what}")).collect()
    }

    /// Takes the whole monitor as BACKCORD's window does: the still picture, the
    /// change as winit makes it, and the picture lifted once it's drawn.
    fn takes(window: HWND, screen: RECT) {
        full_screen::cover(window, true);
        places(window, WS_POPUP | WS_VISIBLE, screen);
        full_screen::lift();
    }

    /// And gives it back, to the place `at`, or maximized as it was.
    fn gives_back(window: HWND, at: RECT) {
        full_screen::leave(window, true);
        places(window, WS_OVERLAPPEDWINDOW | WS_VISIBLE, at);
        full_screen::uncover(window);
        full_screen::lift();
    }

    fn places(window: HWND, style: u32, at: RECT) {
        // SAFETY: the window is this thread's.
        unsafe {
            if GetWindowLongW(window, GWL_STYLE) != style as i32 {
                SetWindowLongW(window, GWL_STYLE, style as i32);
            }
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                at.left,
                at.top,
                at.right - at.left,
                at.bottom - at.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    #[test]
    #[ignore = "opens windows over the whole screen for two minutes: only while nobody uses the PC, with BACKCORD_FLICKER_HUNT=1"]
    fn no_window_flickers_as_it_changes() {
        let last = only_while_away();
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: this process has no window yet; the monitor's place is only
        // written into the structure passed, its size set.
        let read = unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            GetMonitorInfoW(
                MonitorFromWindow(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY),
                &mut info,
            )
        };
        assert_ne!(read, 0, "no monitor");
        // The taskbar may be black: it isn't filmed.
        let (screen, area) = (info.rcMonitor, info.rcWork);
        let (wide, high) = (area.right - area.left, area.bottom - area.top);
        let small = RECT {
            left: area.left + wide / 4,
            top: area.top + high / 4,
            right: area.right - wide / 4,
            bottom: area.bottom - high / 4,
        };
        let _behind = Plain::open(
            windows_sys::w!("backcord-flicker-behind"),
            BEHIND,
            WS_POPUP,
            screen,
        );
        let plain = Plain::open(
            windows_sys::w!("backcord-flicker"),
            WINDOW,
            WS_OVERLAPPEDWINDOW,
            small,
        );
        let window = plain.0;
        window_minimize::attach(window);
        runs(Duration::from_secs(1));
        let mut found = Vec::new();
        for _ in 0..ROUNDS {
            for (from, to) in [
                ("full screen", "back in its place"),
                ("full screen from maximized", "maximized again"),
            ] {
                found.extend(watch(from, area, Does::Stays, || takes(window, screen)));
                found.extend(watch(to, area, Does::Stays, || gives_back(window, small)));
                found.extend(watch("minimized", area, Does::Leaves, || {
                    window_minimize::minimize(window, true);
                }));
                found.extend(watch("back from the taskbar", area, Does::Comes, || {
                    window_minimize::minimize(window, false);
                }));
                // Maximized for the second time through, and restored after it.
                found.extend(watch("maximized or restored", area, Does::Stays, || {
                    window_minimize::toggle_maximize(window);
                }));
            }
            // Whoever comes back finds their desktop at once.
            assert_eq!(input().0, last, "somebody is back: nothing is proved");
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
