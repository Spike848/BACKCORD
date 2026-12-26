//! A Discord Activity's window on Windows (`backcord-iced`'s
//! `call/activities.rs`): WebView2, through wry, filling a window of its own
//! that moves, resizes and closes as any other. Its page is the
//! Activity's, from `{application}.discordsays.com`; addresses elsewhere
//! open in the browser. What the page posts goes to what heard it
//! (`ActivityPage::heard`), whose answers come back on the window's thread
//! and are posted to the page. One lives at a time, on the window's thread;
//! closing it lets the Activity go.

use std::{
    cell::RefCell,
    num::NonZeroIsize,
    sync::{Arc, Mutex},
};

use backcord_core::backcord_discord::net::WebWay;
use backcord_iced::{ActivityPage, ActivityReply};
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
const LOG: &str = "backcord::activity";
/// WebView2's switches: wry's own, then the GPU's and no throttling.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --enable-gpu-rasterization --enable-zero-copy \
    --disable-background-timer-throttling --disable-renderer-backgrounding \
    --disable-backgrounding-occluded-windows --autoplay-policy=no-user-gesture-required";
/// Answers are waiting for the page.
const ANSWERS: u32 = WM_APP + 0x4143;
/// The window goes, outside what asked.
const GO: u32 = WM_APP + 0x4144;

struct Open {
    view: WebView,
    /// After the web view, which goes first.
    window: OwnWindow,
    /// Answers from any thread, posted to the page on this one; None closes.
    waiting: Arc<Mutex<Vec<Option<String>>>>,
    _context: WebContext,
    /// How it connects, through the proxy if any, while it lives.
    _way: WebWay,
}

/// The Activity's window, which goes with it.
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

/// Opens `page` in a window of its own, closing any other: whether it
/// opened.
pub fn open(_owner: &dyn backcord_iced::Window, page: ActivityPage) -> bool {
    close();
    let way = match backcord_core::backcord_discord::net::web_way() {
        Ok(way) => way,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "no way through the proxy for an Activity");
            return false;
        }
    };
    let Some(window) = make_window(&page.title) else {
        tracing::warn!(target: LOG, "could not make a window for an Activity");
        return false;
    };
    let _ = std::fs::create_dir_all(&page.folder);
    let mut context = WebContext::new(Some(page.folder.clone()));
    let waiting: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let queue = waiting.clone();
    let handle = window as isize;
    let reply: ActivityReply = Arc::new(move |answer| {
        queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(answer);
        // SAFETY: posting to a window that has gone does nothing.
        unsafe {
            PostMessageW(handle as HWND, ANSWERS, 0, 0);
        }
    });
    let heard = page.heard.clone();
    let origin = page.origin.clone();
    let browse = page.open;
    let size = client_size(window).unwrap_or((1280, 760));
    let built = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&page.url)
        .with_initialization_script(page.script)
        // YouTube Ad Block, for Watch Together's player: in YouTube's
        // frames alone, while it's on (`backcord_core::youtube_ad_block`).
        .with_initialization_script_for_main_only(
            backcord_core::youtube_ad_block::frame_script().unwrap_or_default(),
            false,
        )
        .with_ipc_handler(move |request| heard(request.body().as_str(), reply.clone()))
        .with_autoplay(true)
        // As Discord's own Chromium runs Activities: drawn on the GPU, and
        // never slowed while the window is behind another or unfocused.
        .with_additional_browser_args(format!("{BROWSER_ARGS}{}", way.arguments))
        .with_background_color((0, 0, 0, 255))
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(size.0.max(1) as u32, size.1.max(1) as u32).into(),
        })
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_default_context_menus(false)
        .with_back_forward_navigation_gestures(false)
        // The Activity's own pages open here, as do Discord's it may need
        // in passing; others open in the browser.
        .with_navigation_handler(move |url| {
            let own = url.starts_with(&origin)
                && url[origin.len()..]
                    .chars()
                    .next()
                    .is_none_or(|next| matches!(next, '/' | '?' | '#'));
            let discord = url.starts_with("https://discord.com/");
            if !own && !discord && !url.starts_with("about:") {
                browse(&url);
                return false;
            }
            true
        })
        .with_new_window_req_handler(move |url, _| {
            browse(&url);
            NewWindowResponse::Deny
        })
        .build_as_child(&Window(window));
    let view = match built {
        Ok(view) => view,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "could not open a web view for an Activity");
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
        waiting,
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

/// Closes the Activity's window, if one is open.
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

fn make_window(title: &str) -> Option<HWND> {
    static CLASS: std::sync::Once = std::sync::Once::new();
    let class_name = w!("BACKCORD_ACTIVITY");
    let title: Vec<u16> = format!("{title} — BACKCORD")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the class names this module's procedure and no other data;
    // the title lives through the call.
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
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            800,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            return None;
        }
        crate::window_place::size(window, 1280, 800);
        Some(window)
    }
}

/// The window's messages: its size fits the web view to it, the answers
/// waiting go to the page, and closing lets the Activity go.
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
        ANSWERS => {
            let mut closing = false;
            OPEN.with_borrow(|open| {
                let Some(open) = open.as_ref().filter(|open| open.window.0 == window) else {
                    return;
                };
                let answers = std::mem::take(
                    &mut *open
                        .waiting
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()),
                );
                // All of them in one script, one trip to the page.
                let mut script =
                    String::from("(() => { const b = window.__backcord; if (!b) return; ");
                let mut any = false;
                for answer in answers {
                    match answer {
                        Some(answer) => {
                            script.push_str("b.deliver(");
                            script.push_str(&answer);
                            script.push_str("); ");
                            any = true;
                        }
                        None => closing = true,
                    }
                }
                script.push_str("})();");
                if any && let Err(error) = open.view.evaluate_script(&script) {
                    tracing::debug!(target: LOG, %error, "answers didn't reach the Activity");
                }
            });
            if closing {
                // SAFETY: the window is alive for this call.
                unsafe {
                    PostMessageW(window, GO, 0, 0);
                }
            }
            0
        }
        WM_CLOSE | GO => {
            tracing::info!(target: LOG, asked = message == GO, "an Activity's window closes");
            let ours =
                OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.window.0 == window));
            if ours {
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
