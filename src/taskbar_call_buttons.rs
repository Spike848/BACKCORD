//! Taskbar Call Buttons (Plugins): Mute, Deafen, Camera and Disconnect
//! under the window's preview in Windows' taskbar, while in a call
//! (`ITaskbarList3::ThumbBarAddButtons`). Explorer takes the buttons once
//! for each taskbar button it makes, so they're added the first time a
//! call shows them and again when it makes the button anew; after that
//! they're only changed, and hidden outside a call. A click comes to the
//! window as `WM_COMMAND` with `THBN_CLICKED`. Elsewhere there's no such
//! bar, and this does nothing.

use backcord_iced::{Thumbar, ThumbarButton};

/// What a click is told to.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows' taskbar only"))]
pub type Clicked = std::sync::Arc<dyn Fn(ThumbarButton) + Send + Sync>;

/// The buttons, left to right; each one's place is its id.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows' taskbar only"))]
const BUTTONS: [ThumbarButton; 4] = [
    ThumbarButton::Mute,
    ThumbarButton::Deafen,
    ThumbarButton::Camera,
    ThumbarButton::Disconnect,
];

/// Shows the buttons as `shown` says; none hides them.
pub fn show(shown: Option<Thumbar>) {
    #[cfg(windows)]
    win::show(shown);
    #[cfg(not(windows))]
    let _ = shown;
}

#[cfg(windows)]
pub use win::attach;

/// A button's picture as an SVG: white lines over a dark edge, so it
/// reads on a light taskbar and a dark one, struck through in red while
/// what it stands for is off; Disconnect is a red handset.
#[cfg_attr(not(windows), allow(dead_code, reason = "Windows' taskbar only"))]
fn svg(button: ThumbarButton, shown: Thumbar) -> String {
    let (shape, struck) = match button {
        ThumbarButton::Mute => (
            r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>"#,
            shown.muted,
        ),
        ThumbarButton::Deafen => (
            r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="4" height="6" rx="1.5"/><rect x="17" y="14" width="4" height="6" rx="1.5"/>"#,
            shown.deafened,
        ),
        ThumbarButton::Camera => (
            r#"<rect x="3" y="7" width="12" height="10" rx="2"/><path d="M15 11l6-3v8l-6-3z"/>"#,
            shown.camera == Some(false),
        ),
        ThumbarButton::Disconnect => {
            return r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M2.5 14.5c5.5-5.5 13.500-5.5 19 0l-2.700 2.700-3.300-1.600v-2.500c-2.200-.7-4.800-.7-7 0v2.500l-3.300 1.600z" fill="#f23f43" stroke="#7a1f21" stroke-width="1" stroke-linejoin="round"/></svg>"##
                .to_owned();
        }
    };
    let lines = |colour: &str, width: f32| {
        format!(
            r#"<g fill="none" stroke="{colour}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{shape}</g>"#
        )
    };
    let strike = if struck {
        r##"<path d="M4 4L20 20" fill="none" stroke="#000" stroke-opacity="0.6" stroke-width="4.500" stroke-linecap="round"/><path d="M4 4L20 20" fill="none" stroke="#f23f43" stroke-width="2.500" stroke-linecap="round"/>"##
    } else {
        ""
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g opacity="0.6">{}</g>{}{strike}</svg>"##,
        lines("#000", 4.0),
        lines("#fff", 2.0),
    )
}

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};

    use ::windows::Win32::{
        Foundation::HWND as ComWindow,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        },
        UI::{
            Shell::{
                ITaskbarList3, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_ENABLED, THBF_HIDDEN,
                THBN_CLICKED, THUMBBUTTON, THUMBBUTTONMASK, TaskbarList,
            },
            WindowsAndMessaging::HICON as ComIcon,
        },
    };
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
                WindowsAndMessaging::{
                    DestroyIcon, GetSystemMetrics, RegisterWindowMessageW, SM_CXSMICON, WM_COMMAND,
                    WM_NCDESTROY,
                },
            },
        },
        w,
    };

    use super::{BUTTONS, Clicked, Thumbar};

    /// The subclass's id on the window, any number of BACKCORD's own but
    /// the unread badge's.
    const SUBCLASS: usize = 0xBC17;

    thread_local! {
        /// The window whose taskbar button has the buttons, on the UI
        /// thread, which makes it and runs its messages.
        static WINDOW: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
        static SHOWN: Cell<Option<Thumbar>> = const { Cell::new(None) };
        /// Explorer has the buttons, for the taskbar button it last made.
        static ADDED: Cell<bool> = const { Cell::new(false) };
        static TASKBAR: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
        /// The message Explorer sends once a window's button is there.
        static BUTTON_MADE: Cell<u32> = const { Cell::new(0) };
        static CLICKED: RefCell<Option<Clicked>> = const { RefCell::new(None) };
    }

    /// The window was made: its clicks are heard, and its buttons shown
    /// once a call has some.
    pub fn attach(window: HWND, clicked: Clicked) {
        if BUTTON_MADE.get() == 0 {
            // SAFETY: registers a message name, a plain call.
            BUTTON_MADE.set(unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
        }
        WINDOW.set(window);
        ADDED.set(false);
        CLICKED.replace(Some(clicked));
        // SAFETY: the window is this thread's; setting the subclass again
        // only replaces it.
        unsafe { SetWindowSubclass(window, Some(follow), SUBCLASS, 0) };
        put();
    }

    pub fn show(shown: Option<Thumbar>) {
        SHOWN.set(shown);
        put();
    }

    /// The window's messages, seen first: its button made, a click on one
    /// of the buttons, or the window going.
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
                ADDED.set(false);
            }
        }
        // A click: the notification in the high word, the button's id in
        // the low one.
        if message == WM_COMMAND
            && WINDOW.get() == window
            && ((wparam >> 16) & 0xffff) as u32 == THBN_CLICKED
            && let Some(button) = BUTTONS.get(wparam & 0xffff)
        {
            let clicked = CLICKED.with_borrow(Clone::clone);
            if let Some(clicked) = clicked {
                clicked(*button);
            }
            return 0;
        }
        // SAFETY: the message as Windows sent it, passed on unchanged.
        let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
        if message == BUTTON_MADE.get() && message != 0 && WINDOW.get() == window {
            ADDED.set(false);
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
                        tracing::warn!(%error, "no taskbar for the call's buttons");
                    }
                }
            }
            taskbar.clone()
        })
    }

    /// Gives the window's taskbar button the buttons as they show now.
    fn put() {
        let window = WINDOW.get();
        if window.is_null() {
            return;
        }
        let shown = SHOWN.get();
        // Never in a call since Explorer made the button: nothing to hide.
        if shown.is_none() && !ADDED.get() {
            return;
        }
        let Some(taskbar) = taskbar() else {
            return;
        };
        // Hidden, each keeps the picture of a call just begun.
        let drawn = shown.unwrap_or(Thumbar {
            muted: false,
            deafened: false,
            camera: None,
        });
        // SAFETY: reads a system metric.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32;
        let mut icons = Vec::with_capacity(BUTTONS.len());
        let buttons: Vec<THUMBBUTTON> = BUTTONS
            .iter()
            .enumerate()
            .map(|(id, button)| {
                let icon = crate::icon::rasterize(super::svg(*button, drawn).as_bytes(), size)
                    .map_or(std::ptr::null_mut(), |picture| crate::icon::hicon(&picture));
                icons.push(icon);
                let mut tip = [0u16; 260];
                for (slot, unit) in tip
                    .iter_mut()
                    .zip(button.label(drawn).encode_utf16().take(259))
                {
                    *slot = unit;
                }
                let hidden = shown.is_none()
                    || (*button == backcord_iced::ThumbarButton::Camera && drawn.camera.is_none());
                THUMBBUTTON {
                    dwMask: THUMBBUTTONMASK(THB_ICON.0 | THB_TOOLTIP.0 | THB_FLAGS.0),
                    iId: id as u32,
                    iBitmap: 0,
                    hIcon: ComIcon(icon),
                    szTip: tip,
                    dwFlags: if hidden { THBF_HIDDEN } else { THBF_ENABLED },
                }
            })
            .collect();
        // SAFETY: the window is this thread's and the buttons live across
        // the call; the taskbar keeps its own copies of the icons.
        let put = unsafe {
            if ADDED.get() {
                taskbar.ThumbBarUpdateButtons(ComWindow(window), &buttons)
            } else {
                taskbar.ThumbBarAddButtons(ComWindow(window), &buttons)
            }
        };
        match put {
            Ok(()) => ADDED.set(true),
            Err(error) => tracing::debug!(%error, "the taskbar took no call buttons"),
        }
        for icon in icons {
            if !icon.is_null() {
                // SAFETY: an icon made above, no longer used.
                unsafe { DestroyIcon(icon) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_draws_and_changes_with_what_it_shows() {
        let call = Thumbar {
            muted: false,
            deafened: false,
            camera: Some(false),
        };
        let muted = Thumbar {
            muted: true,
            ..call
        };
        for button in BUTTONS {
            let picture = crate::icon::rasterize(svg(button, call).as_bytes(), 32).expect("drawn");
            assert_eq!((picture.width, picture.height), (32, 32));
            assert!(picture.pixels.chunks_exact(4).any(|pixel| pixel[3] > 200));
        }
        assert_ne!(
            svg(ThumbarButton::Mute, call),
            svg(ThumbarButton::Mute, muted)
        );
        assert_eq!(
            svg(ThumbarButton::Deafen, call),
            svg(ThumbarButton::Deafen, muted)
        );
        // The camera is struck through while it's off.
        assert!(svg(ThumbarButton::Camera, call).contains("M4 4L20 20"));
    }
}
