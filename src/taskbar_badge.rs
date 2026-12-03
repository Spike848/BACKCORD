//! The number on BACKCORD's taskbar or dock icon, as Discord's unread
//! badge (Settings › Notifications' Enable Unread Message Badge): the
//! mentions and unread DMs waiting. On Windows it's the taskbar button's
//! overlay icon (`ITaskbarList3::SetOverlayIcon`), a red disc with the count,
//! "9+" past nine, put again each time Explorer makes the button anew, as for
//! a window opened again from the tray or after Explorer restarts. On Linux
//! it's the Unity launcher API's `Update` signal on the session bus, which
//! KDE Plasma's task manager, Ubuntu's dock and other docks show on the icon
//! of the desktop entry (`crate::APP_ID`).

/// Puts `count` on the icon; 0 takes the badge away.
pub fn show(count: u64) {
    platform::show(count);
}

#[cfg(windows)]
pub use win::attach;

/// What the badge says: the count, "9+" past nine, none for 0.
fn label(count: u64) -> Option<String> {
    match count {
        0 => None,
        1..=9 => Some(count.to_string()),
        _ => Some("9+".into()),
    }
}

/// A glyph of the badge, as strokes in a box 10 high: its width and its
/// lines, each from one point to the next.
fn glyph(character: char) -> (f32, Vec<[(f32, f32); 2]>) {
    // A seven-segment digit's corners and its segments, a to g.
    const TL: (f32, f32) = (0.0, 0.0);
    const TR: (f32, f32) = (6.0, 0.0);
    const ML: (f32, f32) = (0.0, 5.0);
    const MR: (f32, f32) = (6.0, 5.0);
    const BL: (f32, f32) = (0.0, 10.0);
    const BR: (f32, f32) = (6.0, 10.0);
    const SEGMENTS: [[(f32, f32); 2]; 7] = [
        [TL, TR],
        [TR, MR],
        [MR, BR],
        [BL, BR],
        [ML, BL],
        [TL, ML],
        [ML, MR],
    ];
    let lit = match character {
        '1' => {
            return (
                3.5,
                vec![[(0.0, 2.0), (2.5, 0.0)], [(2.5, 0.0), (2.5, 10.0)]],
            );
        }
        '+' => {
            return (
                5.0,
                vec![[(0.0, 5.0), (5.0, 5.0)], [(2.5, 2.5), (2.5, 7.5)]],
            );
        }
        '0' => "abcdef",
        '2' => "abged",
        '3' => "abgcd",
        '4' => "fgbc",
        '5' => "afgcd",
        '6' => "afgedc",
        '7' => "abc",
        '8' => "abcdefg",
        _ => "abcdfg",
    };
    (
        6.0,
        lit.bytes()
            .map(|segment| SEGMENTS[usize::from(segment - b'a')])
            .collect(),
    )
}

/// The badge's picture for `count`, `size` pixels square: a red disc with
/// the count in white. None for 0.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "Linux's docks draw the count themselves")
)]
fn picture(size: u32, count: u64) -> Option<crate::icon::Rgba> {
    use std::fmt::Write;
    let label = label(count)?;
    let glyphs: Vec<_> = label.chars().map(glyph).collect();
    const GAP: f32 = 1.5;
    let wide: f32 =
        glyphs.iter().map(|(width, _)| width).sum::<f32>() + GAP * (glyphs.len() - 1) as f32;
    // On a disc 20 across, the count 10 high, narrower for "9+".
    let scale = (11.0 / wide).min(1.0);
    let mut x = 10.0 - wide * scale / 2.0;
    let y = 10.0 - 5.0 * scale;
    let mut path = String::new();
    for (width, lines) in glyphs {
        for [from, to] in lines {
            let _ = write!(
                path,
                "M{:.2} {:.2}L{:.2} {:.2}",
                x + from.0 * scale,
                y + from.1 * scale,
                x + to.0 * scale,
                y + to.1 * scale
            );
        }
        x += (width + GAP) * scale;
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 20 20"><circle cx="10" cy="10" r="10" fill="#f23f43"/><path d="{path}" fill="none" stroke="#fff" stroke-width="{:.2}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
        2.3 * scale.max(0.8)
    );
    crate::icon::rasterize(svg.as_bytes(), size)
}

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(not(any(target_os = "linux", windows)))]
use none as platform;
#[cfg(windows)]
use win as platform;

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};

    use ::windows::Win32::{
        Foundation::HWND as ComWindow,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        },
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::HICON as ComIcon,
        },
    };
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
                WindowsAndMessaging::{
                    DestroyIcon, GetSystemMetrics, RegisterWindowMessageW, SM_CXSMICON,
                    WM_NCDESTROY,
                },
            },
        },
        w,
    };

    /// The subclass's id on the window, any number of BACKCORD's own.
    const SUBCLASS: usize = 0xBC0F;

    thread_local! {
        /// The window whose taskbar button shows the badge, on the UI
        /// thread, which makes it and runs its messages.
        static WINDOW: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
        static COUNT: Cell<u64> = const { Cell::new(0) };
        static TASKBAR: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
        /// The message Explorer sends once a window's button is there.
        static BUTTON_MADE: Cell<u32> = const { Cell::new(0) };
    }

    /// The window was made: its button shows the badge once Explorer has
    /// made it, and each time it makes it again.
    pub fn attach(window: HWND) {
        if BUTTON_MADE.get() == 0 {
            // SAFETY: registers a message name, a plain call.
            BUTTON_MADE.set(unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
        }
        WINDOW.set(window);
        // SAFETY: the window is this thread's; setting the subclass again
        // only replaces it.
        unsafe { SetWindowSubclass(window, Some(follow), SUBCLASS, 0) };
        put();
    }

    pub fn show(count: u64) {
        COUNT.set(count);
        put();
    }

    /// The window's messages, seen first: its button made, or the window
    /// going.
    unsafe extern "system" fn follow(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if message == WM_NCDESTROY {
            // SAFETY: the window's own subclass, taken off as it goes.
            unsafe { RemoveWindowSubclass(window, Some(follow), SUBCLASS) };
            if WINDOW.get() == window {
                WINDOW.set(std::ptr::null_mut());
            }
        }
        // SAFETY: the message as Windows sent it, passed on unchanged.
        let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
        if message == BUTTON_MADE.get() && message != 0 && WINDOW.get() == window {
            put();
        }
        result
    }

    /// The taskbar's list, made on first use.
    fn taskbar() -> Option<ITaskbarList3> {
        TASKBAR.with_borrow_mut(|taskbar| {
            if taskbar.is_none() {
                // SAFETY: COM on the UI thread; winit has it there already,
                // which leaves this call nothing to do.
                let made = unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                        .and_then(|list| list.HrInit().map(|()| list))
                };
                match made {
                    Ok(list) => *taskbar = Some(list),
                    Err(error) => {
                        tracing::warn!(%error, "no taskbar for the unread badge");
                    }
                }
            }
            taskbar.clone()
        })
    }

    /// Gives the window's button the badge for the count.
    fn put() {
        let window = WINDOW.get();
        if window.is_null() {
            return;
        }
        let Some(taskbar) = taskbar() else {
            return;
        };
        let count = COUNT.get();
        // SAFETY: reads a system metric.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32;
        let icon = super::picture(size, count)
            .map_or(std::ptr::null_mut(), |picture| crate::icon::hicon(&picture));
        let description: Vec<u16> = super::label(count)
            .unwrap_or_default()
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: the window is this thread's, the icon and the words live
        // across the call; the taskbar keeps its own copy of the icon.
        let put = unsafe {
            taskbar.SetOverlayIcon(
                ComWindow(window),
                ComIcon(icon),
                ::windows::core::PCWSTR(description.as_ptr()),
            )
        };
        if let Err(error) = put {
            tracing::debug!(%error, "the taskbar took no unread badge");
        }
        if !icon.is_null() {
            // SAFETY: the icon made above, no longer used.
            unsafe { DestroyIcon(icon) };
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::HashMap,
        sync::{
            OnceLock,
            mpsc::{self, Receiver, Sender},
        },
    };

    use zbus::zvariant::Value;

    const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
    /// Any object path of BACKCORD's own: docks go by the entry's URI.
    const PATH: &str = "/io/github/spike848/BACKCORD/LauncherEntry";

    /// The counts, for the thread that tells the bus.
    static COUNTS: OnceLock<Option<Sender<u64>>> = OnceLock::new();

    pub fn show(count: u64) {
        let counts = COUNTS.get_or_init(|| {
            let (counts, told) = mpsc::channel();
            std::thread::Builder::new()
                .name("backcord-badge".into())
                .spawn(move || run(told))
                .map_err(|error| tracing::warn!(%error, "no unread badge on the dock"))
                .ok()?;
            Some(counts)
        });
        if let Some(counts) = counts {
            let _ = counts.send(count);
        }
    }

    /// Tells the bus each count, until BACKCORD ends.
    fn run(counts: Receiver<u64>) {
        let connection = match zbus::blocking::Connection::session() {
            Ok(connection) => connection,
            Err(error) => {
                tracing::info!(%error, "no session bus for the dock's unread badge");
                return;
            }
        };
        let entry = format!("application://{}.desktop", crate::APP_ID);
        for count in counts {
            let shown = properties(count);
            if let Err(error) =
                connection.emit_signal(None::<&str>, PATH, INTERFACE, "Update", &(&entry, shown))
            {
                tracing::debug!(%error, "the dock's unread badge wasn't sent");
            }
        }
    }

    /// The `Update` signal's properties: the count, shown unless 0.
    pub(super) fn properties(count: u64) -> HashMap<&'static str, Value<'static>> {
        HashMap::from([
            (
                "count",
                Value::from(i64::try_from(count).unwrap_or(i64::MAX)),
            ),
            ("count-visible", Value::from(count > 0)),
        ])
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod none {
    pub fn show(_: u64) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_badge_says_the_count_and_nine_plus_past_nine() {
        assert_eq!(super::label(0), None);
        assert_eq!(super::label(3).as_deref(), Some("3"));
        assert_eq!(super::label(10).as_deref(), Some("9+"));
    }

    #[test]
    fn the_badge_is_a_red_disc_with_the_count_in_white() {
        assert!(super::picture(32, 0).is_none());
        let red = |pixel: &[u8]| pixel == [0xf2, 0x3f, 0x43, 255];
        let white =
            |pixel: &[u8]| pixel[..3].iter().all(|&channel| channel > 230) && pixel[3] == 255;
        let mut drawn = Vec::new();
        for count in [1, 2, 8, 42] {
            let picture = super::picture(32, count).expect("drawn");
            assert_eq!((picture.width, picture.height), (32, 32));
            let pixels: Vec<&[u8]> = picture.pixels.chunks_exact(4).collect();
            assert!(pixels.iter().any(|pixel| red(pixel)), "{count}");
            assert!(pixels.iter().any(|pixel| white(pixel)), "{count}");
            // Round: the corners are clear.
            assert_eq!(pixels[0][3], 0);
            drawn.push(picture.pixels);
        }
        drawn.dedup();
        assert_eq!(drawn.len(), 4, "each count draws its own");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_dock_is_told_the_count_and_whether_to_show_it() {
        use zbus::zvariant::Value;
        let shown = super::linux::properties(7);
        assert_eq!(shown["count"], Value::from(7i64));
        assert_eq!(shown["count-visible"], Value::from(true));
        assert_eq!(
            super::linux::properties(0)["count-visible"],
            Value::from(false)
        );
    }
}
