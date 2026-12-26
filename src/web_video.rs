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

use backcord_core::backcord_discord::net::WebWay;
use backcord_iced::{WebPage, WebPlace};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            ClientToScreen, CombineRgn, CreateRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                GetActiveWindow, GetAsyncKeyState, SetActiveWindow, VK_ESCAPE, VK_LBUTTON,
                VK_MBUTTON, VK_RBUTTON,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GW_OWNER, GetAncestor,
                GetClientRect, GetCursorPos, GetWindow, GetWindowDisplayAffinity, PostMessageW,
                RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
                SendMessageW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, WA_CLICKACTIVE,
                WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_KILLFOCUS, WM_MOVE, WM_NCACTIVATE,
                WM_SETFOCUS, WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_POPUP,
                WindowFromPoint,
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
/// WebView2's switches, as wry's own, which any given here replace.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --autoplay-policy=no-user-gesture-required";
/// What any other address of it gives.
const NONE: &[u8] = &[];
/// The id of the hook on BACKCORD's window that follows its moves.
const FOLLOW: usize = 0x5745_4256;
/// Asks the player's window to give the keys back to BACKCORD's, posted
/// so it's done outside what asked (WebView2's key event, an activation).
const GIVE_BACK: u32 = WM_APP + 0x5642;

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
    /// How it connects, through the proxy if any, while it lives.
    _way: WebWay,
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
    /// The player took the keys from BACKCORD's window with a click, which
    /// was kept from iced: to it, the window is still the focused one.
    static HELD: Cell<bool> = const { Cell::new(false) };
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
    let way = match backcord_core::backcord_discord::net::web_way() {
        Ok(way) => way,
        Err(error) => {
            tracing::warn!(target: LOG, %error, "no way through the proxy for a video");
            return false;
        }
    };
    let Some(popup) = popup(owner) else {
        tracing::warn!(target: LOG, "could not make a window for a video");
        return false;
    };
    copy_affinity(owner, popup);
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
        // YouTube Ad Block (`backcord_core::youtube_ad_block`): in each of
        // YouTube's frames as it starts, while it's on; nothing while off.
        .with_initialization_script_for_main_only(
            backcord_core::youtube_ad_block::frame_script().unwrap_or_default(),
            false,
        )
        .with_autoplay(true)
        .with_additional_browser_args(format!("{BROWSER_ARGS}{}", way.arguments))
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
    give_back_on_escape(&view, popup, &full);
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
        _way: way,
    }));
    HELD.set(false);
    true
}

/// Whether the pointer is on the player, over what BACKCORD's window shows
/// there.
pub fn pointed() -> bool {
    player_window().is_some_and(under_pointer)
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

/// Leaves the player out of screen captures, or in them, as `window`,
/// BACKCORD's, is now (Blackout Stream), if it's over that one.
pub fn follow_capture(window: HWND) {
    PLAYER.with(|player| {
        if let Ok(player) = player.try_borrow()
            && let Some(player) = player.as_ref()
            && player.owner == window
        {
            copy_affinity(window, player.window.0);
        }
    });
}

/// Has captures show `to` as they show `from`.
fn copy_affinity(from: HWND, to: HWND) {
    let mut affinity = 0;
    // SAFETY: both are this process's top windows, alive for the call; it
    // only reads and sets whether captures show them.
    unsafe {
        if GetWindowDisplayAffinity(from, &mut affinity) != 0 {
            SetWindowDisplayAffinity(to, affinity);
        }
    }
}

/// Lets the web view go, with its window.
pub fn close() {
    // Dropped outside the borrow: WebView2 may call back as it goes.
    let player = PLAYER.take();
    drop(player);
    HELD.set(false);
}

impl Player {
    /// Puts it where it goes: over the whole window while the page is full
    /// screen, else at its place, cut to the part shown, or hidden.
    fn show(&self) {
        let (place, shown, cuts) = match &self.place {
            _ if self.full.get() => {
                let Some((width, height)) = client_size(self.owner) else {
                    return;
                };
                ((0, 0, width, height), None, &[][..])
            }
            Some(place) => (
                (place.x, place.y, place.width, place.height),
                Some(place.shown),
                place.cuts.as_slice(),
            ),
            None => {
                // SAFETY: both windows are alive while the player is; the
                // keys go back to BACKCORD's before the player's hides.
                unsafe {
                    if GetActiveWindow() == self.window.0 {
                        SetActiveWindow(self.owner);
                    }
                    ShowWindow(self.window.0, SW_HIDE);
                }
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
        // list's edge, where BACKCORD draws what's beside it; and less what
        // BACKCORD draws over it, which shows there and takes the pointer.
        let whole = cuts.is_empty()
            && shown.is_none_or(|[sx, sy, sw, sh]| {
                sx <= 0 && sy <= 0 && sx + sw >= width && sy + sh >= height
            });
        let [sx, sy, sw, sh] = shown.unwrap_or([0, 0, width, height]);
        // SAFETY: the window is this player's, alive while it is; a region
        // given to SetWindowRgn is the system's from then on, the cuts are
        // let go once taken out of it, and none takes the cut away.
        unsafe {
            let region = if whole {
                std::ptr::null_mut()
            } else {
                let region = CreateRectRgn(sx, sy, sx + sw, sy + sh);
                for &[cx, cy, cw, ch] in cuts {
                    let cut = CreateRectRgn(cx, cy, cx + cw, cy + ch);
                    CombineRgn(region, region, cut, RGN_DIFF);
                    DeleteObject(cut);
                }
                region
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
/// out of the taskbar and Alt+Tab. Not `WS_EX_NOACTIVATE`: WebView2 then
/// never activates it on a click, and the keys couldn't come to it.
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
            WS_EX_TOOLWINDOW,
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

/// The player's window's messages. A click in it activates it, which gives
/// the player the keys, BACKCORD's window still looking active; activated
/// any other way (Alt+Tab back to BACKCORD lands on it), it gives the keys
/// back to BACKCORD's window, as it does when asked (`GIVE_BACK`). Left
/// for another app, BACKCORD's window hears it lost the focus.
unsafe extern "system" fn popup_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `window` is the player's, alive for the call, and its owner
    // BACKCORD's, alive longer; the messages sent to that are the ones
    // Windows sends it as it's activated and left.
    unsafe {
        let owner = GetWindow(window, GW_OWNER);
        match message {
            GIVE_BACK => {
                if GetActiveWindow() == window {
                    SetActiveWindow(owner);
                }
                return 0;
            }
            WM_ACTIVATE if (wparam & 0xFFFF) as u32 == WA_INACTIVE => {
                let to = lparam as HWND;
                if HELD.get()
                    && !(to == owner || (!to.is_null() && GetAncestor(to, GA_ROOT) == owner))
                {
                    HELD.set(false);
                    SendMessageW(owner, WM_NCACTIVATE, 0, 0);
                }
            }
            WM_ACTIVATE => {
                let clicked = (wparam & 0xFFFF) as u32 == WA_CLICKACTIVE || pressed_on(window);
                if clicked {
                    // The look of BACKCORD's window, which keeps on as the
                    // one in front.
                    SendMessageW(owner, WM_NCACTIVATE, 1, 0);
                } else {
                    PostMessageW(window, GIVE_BACK, 0, 0);
                }
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// The player's window, while there's one and it isn't busy.
fn player_window() -> Option<HWND> {
    PLAYER.with(|player| {
        let player = player.try_borrow().ok()?;
        player.as_ref().map(|player| player.window.0)
    })
}

/// Whether the pointer is on `window`, over what's under it.
fn under_pointer(window: HWND) -> bool {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: these only read where the pointer is and which window is
    // there, and that window's top window.
    unsafe {
        if GetCursorPos(&mut at) == 0 {
            return false;
        }
        let under = WindowFromPoint(at);
        !under.is_null() && GetAncestor(under, GA_ROOT) == window
    }
}

/// Whether a mouse button is down on `window`: a click going to it.
fn pressed_on(window: HWND) -> bool {
    // SAFETY: this only reads whether the buttons are held.
    let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .into_iter()
        .any(|button| unsafe { GetAsyncKeyState(i32::from(button)) } < 0);
    down && under_pointer(window)
}

/// BACKCORD's window's messages: as it moves or resizes, the player's
/// window goes with it; as a click gives the player the keys, iced isn't
/// told the window lost them (`HELD`), so it stays focused to BACKCORD:
/// its look, its keybinds, what it marks read.
unsafe extern "system" fn follow_owner(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_NCACTIVATE if wparam == 0 && player_window().is_some_and(pressed_on) => {
            HELD.set(true);
            // SAFETY: the message Windows sent, told the window stays
            // active.
            return unsafe { DefSubclassProc(window, message, 1, lparam) };
        }
        WM_KILLFOCUS => {
            let to = wparam as HWND;
            let to_player = player_window().is_some_and(|player| {
                // SAFETY: this only reads the top window of the one taking
                // the focus.
                !to.is_null() && unsafe { GetAncestor(to, GA_ROOT) } == player
            });
            if HELD.get() || to_player {
                HELD.set(true);
                return 0;
            }
        }
        WM_SETFOCUS => HELD.set(false),
        _ => {}
    }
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

/// Escape in the player gives the keys back to BACKCORD's window, unless
/// the page is full screen, which Escape leaves first.
fn give_back_on_escape(view: &WebView, popup: HWND, full: &Rc<Cell<bool>>) {
    use webview2_com::{
        AcceleratorKeyPressedEventHandler,
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
            ICoreWebView2AcceleratorKeyPressedEventArgs,
        },
    };
    let full = full.clone();
    let popup = popup as isize;
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2AcceleratorKeyPressedEventArgs>| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut key = 0;
            // SAFETY: WebView2 hands the key's details, alive for the call;
            // this reads two of them, and posts to the player's window,
            // which is alive while its web view raises events.
            unsafe {
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut key)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && key == u32::from(VK_ESCAPE)
                    && !full.get()
                {
                    PostMessageW(popup as HWND, GIVE_BACK, 0, 0);
                }
            }
            Ok(())
        },
    ));
    let mut token = 0;
    // SAFETY: the controller is wry's, alive here; WebView2 keeps the
    // handler until the web view goes.
    let added = unsafe {
        view.controller()
            .add_AcceleratorKeyPressed(&handler, &mut token)
    };
    if let Err(error) = added {
        tracing::debug!(target: LOG, %error, "Escape in a video's player can't give the keys back");
    }
}
