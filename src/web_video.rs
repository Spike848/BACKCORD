//! The web view a card's YouTube, TikTok or Instagram video plays in on
//! Windows (`backcord-iced`'s `web_video.rs`): WebView2, through wry, in a
//! borderless window of its own that BACKCORD's window owns, put over the
//! card's picture and cut to the part of it the list shows. Not a child of
//! BACKCORD's window: the window's GPU surface is drawn over its children,
//! while a window it owns stays above it, moves to the front and the back
//! with it, and hides while it's minimized. It never takes the focus from
//! BACKCORD's window, so the keys stay there; the player takes the pointer.
//! It keeps its data in BACKCORD's data folder, apart from the browser's,
//! opens only the page holding the player, and hands every other page it's
//! asked to open to the browser. The page's full screen fills BACKCORD's
//! window. One lives at a time, on the window's thread.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    num::NonZeroIsize,
    rc::Rc,
};

use backcord_iced::{WebPage, WebPlace};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{ClientToScreen, CreateRectRgn, SetWindowRgn},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, MA_NOACTIVATE,
                RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
                SetWindowPos, ShowWindow, WM_MOUSEACTIVATE, WM_MOVE, WM_SIZE, WNDCLASSEXW,
                WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    w,
};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    http::{Response, StatusCode, header::CONTENT_TYPE},
};

/// The page holding the player, served by BACKCORD itself: wry names the
/// scheme `backcord` so on Windows, over HTTPS.
const PAGE: &str = "https://backcord.localhost/";
/// The log's name for these, under BACKCORD's own, which the log keeps
/// (the binary's own name isn't).
const LOG: &str = "backcord::web_video";
/// What any other address of it gives.
const NONE: &[u8] = &[];
/// The id of the hook on BACKCORD's window that follows its moves.
const FOLLOW: usize = 0x5745_4256;

struct Player {
    view: WebView,
    /// The window it's in, which goes after it, and BACKCORD's, which
    /// owns that.
    window: Popup,
    owner: HWND,
    /// Where it was last put, in BACKCORD's window: none while hidden.
    place: Option<WebPlace>,
    /// The page shows something full screen, which fills the window.
    full: Rc<Cell<bool>>,
    /// Kept while the web view lives, as wry asks.
    _context: WebContext,
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

/// The web view's window, as wry takes a parent.
struct Window(HWND);

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: the window is this module's, alive until the player
        // that holds it goes, after its web view.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        })
    }
}

/// Opens `page` in a web view over `window`, hidden until placed.
pub fn open(window: &dyn backcord_iced::Window, page: WebPage) -> bool {
    close();
    let Some(owner) = owner(window) else {
        return false;
    };
    let Some(popup) = popup(owner) else {
        tracing::warn!(target: LOG, "could not make a window for a video");
        return false;
    };
    let _ = std::fs::create_dir_all(&page.folder);
    let mut context = WebContext::new(Some(page.folder));
    let html: Cow<'static, [u8]> = Cow::Owned(page.html.into_bytes());
    let browse = page.open;
    let built = WebViewBuilder::new_with_web_context(&mut context)
        .with_https_scheme(true)
        .with_custom_protocol("backcord".into(), move |_, request| {
            let found = request.uri().path() == "/";
            Response::builder()
                .status(if found {
                    StatusCode::OK
                } else {
                    StatusCode::NOT_FOUND
                })
                .header(CONTENT_TYPE, "text/html; charset=utf-8")
                .body(if found {
                    html.clone()
                } else {
                    Cow::Borrowed(NONE)
                })
                .unwrap_or_else(|_| Response::new(Cow::Borrowed(NONE)))
        })
        .with_url(PAGE)
        .with_autoplay(true)
        .with_focused(false)
        .with_background_color((0, 0, 0, 255))
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(1, 1).into(),
        })
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_back_forward_navigation_gestures(false)
        // Only BACKCORD's page opens here; another the page or its player
        // goes to opens in the browser.
        .with_navigation_handler(move |url| {
            let own = url.starts_with(PAGE);
            if !own {
                browse(&url);
            }
            own
        })
        .with_new_window_req_handler(move |url, _| {
            browse(&url);
            NewWindowResponse::Deny
        })
        .build_as_child(&Window(popup));
    let view = match built {
        Ok(view) => view,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "could not open a web view for a video");
            drop(Popup(popup));
            return false;
        }
    };
    let full = Rc::new(Cell::new(false));
    follow_full_screen(&view, &full);
    // SAFETY: `owner` is BACKCORD's window, alive while iced runs this;
    // the hook goes with the player (`Drop`), before the window can.
    unsafe { SetWindowSubclass(owner, Some(follow_owner), FOLLOW, 0) };
    PLAYER.set(Some(Player {
        view,
        window: Popup(popup),
        owner,
        place: None,
        full,
        _context: context,
    }));
    true
}

/// Puts the web view at `place`, or hides it.
pub fn place(place: Option<WebPlace>) {
    PLAYER.with_borrow_mut(|player| {
        if let Some(player) = player {
            player.place = place;
            player.show();
        }
    });
}

/// Lets the web view go, with its window.
pub fn close() {
    // Dropped outside the borrow: WebView2 may call back as it goes.
    let player = PLAYER.take();
    drop(player);
}

impl Player {
    /// Puts it where it goes: over the whole window while the page is full
    /// screen, else at its place, cut to the part shown, or hidden.
    fn show(&self) {
        let (place, shown) = match self.place {
            _ if self.full.get() => {
                let Some((width, height)) = client_size(self.owner) else {
                    return;
                };
                ((0, 0, width, height), None)
            }
            Some(place) => (
                (place.x, place.y, place.width, place.height),
                Some(place.shown),
            ),
            None => {
                // SAFETY: the window is this player's, alive while it is.
                unsafe { ShowWindow(self.window.0, SW_HIDE) };
                return;
            }
        };
        let (x, y, width, height) = place;
        let mut at = POINT { x, y };
        // SAFETY: both windows are alive while the player is; this reads
        // where BACKCORD's window's content is on the screen and moves the
        // player's window there, without taking the focus.
        unsafe {
            ClientToScreen(self.owner, &mut at);
            SetWindowPos(
                self.window.0,
                std::ptr::null_mut(),
                at.x,
                at.y,
                width.max(1),
                height.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
            );
        }
        let _ = self.view.set_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(width.max(1) as u32, height.max(1) as u32).into(),
        });
        // Cut to what the list shows: the rest of the card is under the
        // list's edge, where BACKCORD draws what's beside it.
        let whole = shown.is_none_or(|[sx, sy, sw, sh]| {
            sx <= 0 && sy <= 0 && sx + sw >= width && sy + sh >= height
        });
        // SAFETY: the window is this player's, alive while it is; a region
        // given to SetWindowRgn is the system's from then on, and none
        // takes the cut away.
        unsafe {
            let region = match shown {
                Some([sx, sy, sw, sh]) if !whole => CreateRectRgn(sx, sy, sx + sw, sy + sh),
                _ => std::ptr::null_mut(),
            };
            SetWindowRgn(self.window.0, region, 1);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: the hook was set on the owner when the player was made.
        unsafe {
            RemoveWindowSubclass(self.owner, Some(follow_owner), FOLLOW);
        }
    }
}

/// The player's own window, which goes with it.
struct Popup(HWND);

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: the window is this module's, and nothing else holds it:
        // the web view in it went before it.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

/// BACKCORD's window, as Windows names it.
fn owner(window: &dyn backcord_iced::Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

/// A borderless window `owner` owns, hidden, that the web view goes in:
/// out of the taskbar and Alt+Tab, and never activated.
fn popup(owner: HWND) -> Option<HWND> {
    static CLASS: std::sync::Once = std::sync::Once::new();
    let class_name = w!("BACKCORD_WEB_VIDEO");
    // SAFETY: the class names this module's procedure and no other data;
    // the window is made with it, owned by BACKCORD's, which is alive
    // while iced runs this.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        CLASS.call_once(|| {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(popup_procedure),
                hInstance: instance,
                lpszClassName: class_name,
                // SAFETY: an all-zero WNDCLASSEXW is "nothing" for each of
                // the other fields.
                ..std::mem::zeroed()
            };
            RegisterClassExW(&class);
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name,
            std::ptr::null(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            owner,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        (!window.is_null()).then_some(window)
    }
}

/// The player's window's messages: a press on it doesn't activate it, so
/// BACKCORD's window keeps the focus.
unsafe extern "system" fn popup_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    // SAFETY: what Windows passed, passed on.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// BACKCORD's window's messages: as it moves or resizes, the player's
/// window goes with it.
unsafe extern "system" fn follow_owner(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if matches!(message, WM_MOVE | WM_SIZE) {
        PLAYER.with(|player| {
            // Borrowed already while it's placed or made: placed then.
            if let Ok(player) = player.try_borrow()
                && let Some(player) = player.as_ref()
            {
                player.show();
            }
        });
    }
    // SAFETY: what Windows passed, passed on to the window's own procedure.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// The size of `window`'s content, in its pixels.
fn client_size(window: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `window` is BACKCORD's, alive while the player is; this only
    // reads its size.
    let read = unsafe { GetClientRect(window, &mut rect) != 0 };
    read.then_some((rect.right - rect.left, rect.bottom - rect.top))
}

/// Follows the page going full screen and back, filling BACKCORD's window
/// meanwhile.
fn follow_full_screen(view: &WebView, full: &Rc<Cell<bool>>) {
    use webview2_com::{
        ContainsFullScreenElementChangedEventHandler,
        Microsoft::Web::WebView2::Win32::ICoreWebView2,
    };
    let full = full.clone();
    let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(
        move |sender: Option<ICoreWebView2>, _| {
            let mut contains = windows::core::BOOL::default();
            if let Some(sender) = sender {
                // SAFETY: WebView2 hands the web view it raised this for,
                // alive for the call; this only reads a flag of it.
                unsafe { sender.ContainsFullScreenElement(&mut contains)? };
            }
            full.set(contains.as_bool());
            PLAYER.with(|player| {
                // Raised while the web view is being made or let go, it's
                // borrowed already: it's placed when that's done.
                if let Ok(player) = player.try_borrow()
                    && let Some(player) = player.as_ref()
                {
                    player.show();
                }
            });
            Ok(())
        },
    ));
    let mut token = 0;
    // SAFETY: the web view is wry's, alive here; WebView2 keeps the handler
    // until the web view goes.
    let added = unsafe {
        view.webview()
            .add_ContainsFullScreenElementChanged(&handler, &mut token)
    };
    if let Err(error) = added {
        tracing::debug!(target: LOG, %error, "a video's page can't go full screen");
    }
}
