//! Discord's captchas in a small window of BACKCORD's own on Windows:
//! WebView2, through wry, showing the captcha's page that
//! `backcord_discord::captcha` serves on the loopback address, rather than
//! the browser. The page tells the window when it's solved, and the window
//! closes. Its web view keeps its data in a folder of its own, so hCaptcha
//! knows it again next time. One lives at a time, on the window's thread.

use std::{cell::RefCell, num::NonZeroIsize, path::PathBuf};

use backcord_core::backcord_discord::net::WebWay;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
            PostMessageW, RegisterClassExW, SW_SHOW, SetForegroundWindow, ShowWindow, WM_APP,
            WM_CLOSE, WM_SETFOCUS, WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
        },
    },
    w,
};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
};

/// The log's name for these.
const LOG: &str = "backcord::captcha";
/// WebView2's switches, as wry's own, which any given here replace.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
/// The window goes: the captcha is solved.
const GO: u32 = WM_APP + 0x4341;

struct Open {
    view: WebView,
    /// After the web view, which goes first.
    window: OwnWindow,
    url: String,
    _context: WebContext,
    /// How it connects, through the proxy if any, while it lives.
    _way: WebWay,
}

struct OwnWindow(HWND);

impl Drop for OwnWindow {
    fn drop(&mut self) {
        // SAFETY: the window is this module's; the web view in it went
        // before it.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

struct Window(HWND);

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: the window is this module's, alive while its web view is.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        })
    }
}

/// Opens the captcha's page at `url` in a window of its own, closing any
/// other: whether it opened. Links in it elsewhere open in `browse`.
pub fn open(url: &str, folder: PathBuf, browse: fn(&str)) -> bool {
    dismissed();
    close();
    let way = match backcord_core::backcord_discord::net::web_way() {
        Ok(way) => way,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "no way through the proxy for a captcha");
            return false;
        }
    };
    let Some(window) = make_window() else {
        tracing::warn!(target: LOG, "could not make a window for a captcha");
        return false;
    };
    let _ = std::fs::create_dir_all(&folder);
    let mut context = WebContext::new(Some(folder));
    let handle = window as isize;
    let page = url.to_owned();
    let size = client_size(window).unwrap_or((460, 700));
    let built = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        // The page says "solved" once BACKCORD has the solution.
        .with_ipc_handler(move |request| {
            if request.body() == "solved" {
                // SAFETY: posting to a window that has gone does nothing.
                unsafe {
                    PostMessageW(handle as HWND, GO, 0, 0);
                }
            }
        })
        .with_additional_browser_args(format!("{BROWSER_ARGS}{}", way.arguments))
        .with_background_color((30, 31, 34, 255))
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(size.0.max(1) as u32, size.1.max(1) as u32).into(),
        })
        .with_devtools(false)
        .with_default_context_menus(false)
        .with_back_forward_navigation_gestures(false)
        // Only the captcha's page here; hCaptcha's links open in the browser.
        .with_navigation_handler(move |to: String| {
            if to == page || to.starts_with("about:") {
                return true;
            }
            browse(&to);
            false
        })
        .with_new_window_req_handler(move |to: String, _| {
            browse(&to);
            NewWindowResponse::Deny
        })
        .build_as_child(&Window(window));
    let view = match built {
        Ok(view) => view,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "could not open a web view for a captcha");
            // SAFETY: the window is this module's, and nothing holds it.
            unsafe {
                DestroyWindow(window);
            }
            return false;
        }
    };
    OPEN.set(Some(Open {
        view,
        window: OwnWindow(window),
        url: url.to_owned(),
        _context: context,
        _way: way,
    }));
    // SAFETY: the window is alive, just made.
    unsafe {
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
    }
    true
}

/// Tells who waits for the captcha shown that its window goes unsolved.
fn dismissed() {
    OPEN.with_borrow(|open| {
        if let Some(open) = open {
            backcord_core::backcord_discord::captcha::closed(&open.url);
        }
    });
}

/// Closes the captcha's window, if one is open.
pub fn close() {
    // Dropped outside the borrow: WebView2 may call back as it goes.
    let open = OPEN.take();
    drop(open);
}

fn client_size(window: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: the window is alive; this only reads its size.
    (unsafe { GetClientRect(window, &mut rect) } != 0)
        .then(|| (rect.right - rect.left, rect.bottom - rect.top))
}

fn make_window() -> Option<HWND> {
    static CLASS: std::sync::Once = std::sync::Once::new();
    let class_name = w!("BACKCORD_CAPTCHA");
    let title = w!("Captcha — BACKCORD");
    // SAFETY: the class names this module's procedure and no other data.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        CLASS.call_once(|| {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: class_name,
                // SAFETY: an all-zero WNDCLASSEXW is "nothing" for each of
                // the other fields.
                ..std::mem::zeroed()
            };
            RegisterClassExW(&class);
        });
        let window = CreateWindowExW(
            0,
            class_name,
            title,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            480,
            760,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            return None;
        }
        crate::window_place::size(window, 480, 760);
        Some(window)
    }
}

/// The window's messages: its size fits the web view to it, and closing,
/// or the captcha solved, lets it go.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_SIZE => {
            if let Some((width, height)) = client_size(window) {
                OPEN.with_borrow(|open| {
                    if let Some(open) = open.as_ref().filter(|open| open.window.0 == window) {
                        let _ = open.view.set_bounds(Rect {
                            position: PhysicalPosition::new(0, 0).into(),
                            size: PhysicalSize::new(width.max(1) as u32, height.max(1) as u32)
                                .into(),
                        });
                    }
                });
            }
            0
        }
        // The keys go to the page, not to the window around it.
        WM_SETFOCUS => {
            OPEN.with_borrow(|open| {
                if let Some(open) = open.as_ref().filter(|open| open.window.0 == window) {
                    let _ = open.view.focus();
                }
            });
            0
        }
        WM_CLOSE | GO => {
            let ours =
                OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.window.0 == window));
            if ours {
                if message == WM_CLOSE {
                    dismissed();
                }
                close();
            } else {
                // SAFETY: a window of this class nothing holds any more.
                unsafe {
                    DestroyWindow(window);
                }
            }
            0
        }
        // SAFETY: the system's own handling of the rest.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
