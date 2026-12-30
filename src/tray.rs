//! BACKCORD's icon in the system tray, which keeps BACKCORD running with its window
//! closed: a StatusNotifierItem on Linux, on the session bus BACKCORD is given,
//! and a notification-area icon on Windows. Clicking it opens the window; its
//! menu, as Discord's, opens BACKCORD, sets the status, toggles Mute and
//! Deafen, and Disable All Notification Sounds, opens Settings, checks for
//! updates, leaves a call and quits.

use std::cell::Cell;

/// The xdg-activation token of the tray click or Open BACKCORD that is
/// opening the window, which lets a Wayland window come to the front.
#[cfg(target_os = "linux")]
static TOKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The token of the tray click that asked for the window, once.
pub fn take_activation_token() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        TOKEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// What the tray asks for, or says, handed to the [`Chosen`] the tray was
/// started with, from the tray's own thread or window procedure: each window
/// toolkit takes it onto its event loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Open,
    Disconnect,
    Quit,
    /// A tray came or went, which decides what closing the window does.
    Available,
    Mute,
    Deafen,
    Sounds,
    Settings,
    Updates,
    Status(Status),
    /// The pointer rests on the icon or presses it: the window may be asked
    /// for next.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "only Windows tells of the pointer over an icon")
    )]
    Near,
}

/// What the icon and its menu show.
pub use backcord_iced::TrayShown as Shown;
/// The statuses the menu sets.
pub use backcord_iced::TrayStatus as Status;

/// The menu's rows, top to bottom, for what `shown` says: a label, the
/// choice and whether it's ticked, or `None` for a separator. Labels are in
/// the language BACKCORD shows.
fn menu(shown: Shown) -> Vec<Option<(&'static str, Choice, bool)>> {
    let tr = backcord_iced::tr;
    let mut rows = vec![Some((tr("Open BACKCORD"), Choice::Open, false)), None];
    if let Some(status) = shown.status {
        rows.extend(
            Status::ALL.map(|each| Some((each.label(), Choice::Status(each), each == status))),
        );
        rows.push(None);
    }
    rows.push(Some((tr("Mute"), Choice::Mute, shown.muted)));
    rows.push(Some((tr("Deafen"), Choice::Deafen, shown.deafened)));
    rows.push(Some((
        tr("Disable All Notification Sounds"),
        Choice::Sounds,
        shown.sounds_off,
    )));
    if shown.call {
        rows.push(Some((tr("Disconnect"), Choice::Disconnect, false)));
    }
    rows.push(Some((tr("Settings"), Choice::Settings, false)));
    if shown.updates {
        rows.push(Some((tr("Check for updates"), Choice::Updates, false)));
    }
    rows.push(None);
    rows.push(Some((tr("Quit"), Choice::Quit, false)));
    rows
}

/// Where the tray's choices go. It runs off the window's event loop, so it
/// only hands the choice on.
pub type Chosen = std::sync::Arc<dyn Fn(Choice) + Send + Sync>;

pub struct Tray {
    platform: platform::Tray,
    shown: Cell<Shown>,
}

impl Tray {
    /// Puts BACKCORD's icon in the tray. `chosen` is handed what the person
    /// picked. `None` where there's no tray to use. On Windows it starts on
    /// the window's thread, whose message loop runs the icon's window.
    pub fn start(chosen: Chosen) -> Option<Self> {
        let platform = platform::Tray::start(chosen)?;
        Some(Self {
            platform,
            shown: Cell::new(Shown::default()),
        })
    }

    /// Whether a tray shows the icon now, so the window can close into it.
    pub fn available(&self) -> bool {
        self.platform.available()
    }

    /// Shows the icon's badge and the call's Disconnect, telling the tray
    /// only when they change.
    pub fn show(&self, shown: Shown) {
        if self.shown.replace(shown) != shown {
            self.platform.show(shown);
        }
    }
}

/// What the icon's corner shows, as Discord's tray icons do: headphones
/// struck through while deafened, else a microphone struck through while
/// muted, else a dot while a mention or a DM waits unread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Badge {
    None,
    Unread,
    Muted,
    Deafened,
}

impl Badge {
    /// Each, in the order the platforms keep their icons.
    const ALL: [Self; 4] = [Self::None, Self::Unread, Self::Muted, Self::Deafened];

    fn of(shown: Shown) -> Self {
        if shown.deafened {
            Self::Deafened
        } else if shown.muted {
            Self::Muted
        } else if shown.unread {
            Self::Unread
        } else {
            Self::None
        }
    }

    /// Its place in [`Badge::ALL`].
    fn index(self) -> usize {
        self as usize
    }

    /// What the tooltip adds.
    #[cfg_attr(
        not(target_os = "linux"),
        allow(dead_code, reason = "only Linux's tooltip says more than BACKCORD")
    )]
    fn description(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Unread => backcord_iced::tr("Unread messages"),
            Self::Muted => backcord_iced::tr("Muted"),
            Self::Deafened => backcord_iced::tr("Deafened"),
        }
    }
}

/// What the icon is drawn from: Custom App Icon's picture, when one is
/// chosen, else BACKCORD's logo (packaging/backcord-logo.png). Read again each
/// time, as each badge's icon is made once: kept, it held 256 KB for good.
fn source() -> Option<image::RgbaImage> {
    if let Some(icon) = backcord_iced::custom_icon()
        && let Some(picture) = image::RgbaImage::from_raw(icon.side, icon.side, icon.pixels.clone())
    {
        return Some(picture);
    }
    image::load_from_memory(backcord_iced::LOGO)
        .ok()
        .map(|picture| picture.to_rgba8())
}

/// [`logo_of`] the picture there is now.
#[cfg(any(windows, test))]
fn logo(size: u32, badge: Badge) -> Option<crate::icon::Rgba> {
    logo_of(&source()?, size, badge)
}

/// `source`, `size` pixels square, with its [`Badge`] cut into its corner: a
/// red dot, or a red disc with a white microphone or headphones struck
/// through.
fn logo_of(source: &image::RgbaImage, size: u32, badge: Badge) -> Option<crate::icon::Rgba> {
    let mut pixels =
        image::imageops::resize(source, size, size, image::imageops::FilterType::Lanczos3)
            .into_raw();
    let glyph = match badge {
        Badge::None => None,
        Badge::Unread => Some(None),
        Badge::Muted => Some(Some(
            include_str!("../crates/backcord-iced-kit/icons/discord/microphone-slash.svg")
                .as_bytes(),
        )),
        Badge::Deafened => Some(Some(
            include_str!("../crates/backcord-iced-kit/icons/discord/headphones-slash.svg")
                .as_bytes(),
        )),
    };
    if let Some(glyph) = glyph {
        let side = size as f32;
        // A struck-through glyph needs a larger disc than the dot to read.
        let (centre, ring, dot) = match glyph {
            None => (0.74 * side, 0.21 * side, 0.15 * side),
            Some(_) => (0.7 * side, 0.34 * side, 0.29 * side),
        };
        for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let x = (index as u32 % size) as f32 + 0.5;
            let y = (index as u32 / size) as f32 + 0.5;
            let distance = ((x - centre).powi(2) + (y - centre).powi(2)).sqrt();
            let cut = (ring - distance + 0.5).clamp(0.0, 1.0);
            let cover = (dot - distance + 0.5).clamp(0.0, 1.0);
            let alpha = f32::from(pixel[3]) / 255.0 * (1.0 - cut);
            let out = cover + alpha * (1.0 - cover);
            if out > 0.0 {
                let red = [0xf0 as f32, 0x54 as f32, 0x5e as f32];
                for channel in 0..3 {
                    let mixed =
                        red[channel] * cover + f32::from(pixel[channel]) * alpha * (1.0 - cover);
                    pixel[channel] = (mixed / out).round().clamp(0.0, 255.0) as u8;
                }
            }
            pixel[3] = (out * 255.0).round() as u8;
        }
        if let Some(svg) = glyph {
            // White, a little inside the disc, over its red.
            let svg = String::from_utf8_lossy(svg).replace("#000", "#fff");
            let across = (dot * 1.3).round().max(1.0) as u32;
            if let Some(mark) = crate::icon::rasterize(svg.as_bytes(), across) {
                let left = (centre - mark.width as f32 / 2.0).round().max(0.0) as u32;
                let top = (centre - mark.height as f32 / 2.0).round().max(0.0) as u32;
                for (index, over) in mark.pixels.chunks_exact(4).enumerate() {
                    let x = left + index as u32 % mark.width;
                    let y = top + index as u32 / mark.width;
                    if x >= size || y >= size {
                        continue;
                    }
                    let at = ((y * size + x) * 4) as usize;
                    let alpha = f32::from(over[3]) / 255.0;
                    let pixel = &mut pixels[at..at + 4];
                    for channel in 0..3 {
                        let mixed = f32::from(over[channel]) * alpha
                            + f32::from(pixel[channel]) * (1.0 - alpha);
                        pixel[channel] = mixed.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    Some(crate::icon::Rgba {
        width: size,
        height: size,
        pixels,
    })
}

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(not(any(target_os = "linux", windows)))]
use none as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };

    use ksni::{
        MenuItem,
        menu::{CheckmarkItem, StandardItem},
    };

    use super::{Choice, Shown};

    /// The tray's sizes of the icon; the tray scales the nearest.
    const SIZES: [u32; 2] = [32, 64];

    pub struct Tray {
        updates: mpsc::Sender<Shown>,
        /// Registered with a running StatusNotifierWatcher.
        online: Arc<AtomicBool>,
    }

    impl Tray {
        pub fn start(chosen: super::Chosen) -> Option<Self> {
            let source = super::source();
            let icons = |badge| {
                SIZES
                    .iter()
                    .filter_map(|&size| super::logo_of(source.as_ref()?, size, badge))
                    .map(|pixels| ksni::Icon {
                        width: pixels.width as i32,
                        height: pixels.height as i32,
                        // ARGB, in network byte order.
                        data: pixels
                            .pixels
                            .chunks_exact(4)
                            .flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]])
                            .collect(),
                    })
                    .collect()
            };
            let online = Arc::new(AtomicBool::new(false));
            let item = Item {
                shown: Shown::default(),
                icons: super::Badge::ALL.map(icons),
                chosen,
                online: online.clone(),
            };
            let (updates, shown) = mpsc::channel();
            // Registering waits on the bus, and so does each update.
            let started = std::thread::Builder::new()
                .name("backcord-tray".into())
                .spawn(move || run(item, shown));
            if let Err(error) = started {
                tracing::warn!(%error, "could not start the tray icon");
                return None;
            }
            Some(Self { updates, online })
        }

        pub fn available(&self) -> bool {
            self.online.load(Ordering::Relaxed)
        }

        pub fn show(&self, shown: Shown) {
            let _ = self.updates.send(shown);
        }
    }

    fn run(item: Item, shown: mpsc::Receiver<Shown>) {
        use ksni::blocking::TrayMethods;
        let online = item.online.clone();
        let chosen = item.chosen.clone();
        // Until registering says otherwise; it reports a missing watcher.
        online.store(true, Ordering::Relaxed);
        // A tray that starts after BACKCORD, or comes back, still gets the icon.
        let handle = match item.assume_sni_available(true).spawn() {
            Ok(handle) => handle,
            Err(error) => {
                online.store(false, Ordering::Relaxed);
                tracing::info!(%error, "no tray icon; closing the window quits BACKCORD");
                return;
            }
        };
        if online.load(Ordering::Relaxed) {
            tracing::info!("tray icon shown");
            choose(&chosen, Choice::Available);
        }
        for shown in shown {
            handle.update(|item| item.shown = shown);
        }
        handle.shutdown().wait();
    }

    struct Item {
        shown: Shown,
        /// The icon with each badge, in [`super::Badge::ALL`]'s order.
        icons: [Vec<ksni::Icon>; 4],
        chosen: super::Chosen,
        online: Arc<AtomicBool>,
    }

    fn choose(chosen: &super::Chosen, choice: Choice) {
        // KDE Plasma sends a click on the icon or a menu item its
        // xdg-activation token just before the click, and ksni hands it to
        // the click. Most other trays, such as Waybar, send none.
        // Settings and Check for updates open the window too.
        if matches!(choice, Choice::Open | Choice::Settings | Choice::Updates) {
            *super::TOKEN
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                ksni::current_xdg_activation_token();
        }
        chosen(choice);
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "backcord".into()
        }

        fn title(&self) -> String {
            "BACKCORD".into()
        }

        fn category(&self) -> ksni::Category {
            ksni::Category::Communications
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icons[super::Badge::of(self.shown).index()].clone()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "BACKCORD".into(),
                description: super::Badge::of(self.shown).description().into(),
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            choose(&self.chosen, Choice::Open);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            super::menu(self.shown)
                .into_iter()
                .map(|row| match row {
                    None => MenuItem::Separator,
                    Some((label, choice, ticked)) => {
                        let activate =
                            Box::new(move |item: &mut Self| choose(&item.chosen, choice));
                        match choice {
                            Choice::Mute | Choice::Deafen | Choice::Sounds => CheckmarkItem {
                                label: label.into(),
                                checked: ticked,
                                activate,
                                ..Default::default()
                            }
                            .into(),
                            _ => StandardItem {
                                label: label.into(),
                                icon_name: if ticked { "object-select-symbolic" } else { "" }
                                    .into(),
                                activate,
                                ..Default::default()
                            }
                            .into(),
                        }
                    }
                })
                .collect()
        }

        fn watcher_online(&self) {
            tracing::info!("tray icon shown");
            self.online.store(true, Ordering::Relaxed);
            choose(&self.chosen, Choice::Available);
        }

        fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
            tracing::info!(?reason, "no tray to show the icon");
            self.online.store(false, Ordering::Relaxed);
            choose(&self.chosen, Choice::Available);
            // Wait for it to come back.
            true
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{
        cell::{Cell, RefCell},
        time::{Duration, Instant},
    };

    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Shell::{
                    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                    NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, Shell_NotifyIconW,
                },
                WindowsAndMessaging::{
                    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
                    DestroyMenu, DestroyWindow, GetCursorPos, GetSystemMetrics, HICON, MF_CHECKED,
                    MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW,
                    SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem, TPM_NONOTIFY,
                    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CONTEXTMENU,
                    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_RBUTTONUP, WM_USER,
                    WNDCLASSW, WS_OVERLAPPED,
                },
            },
        },
        w,
    };

    use super::{Choice, Shown};

    /// The message the icon sends the hidden window with what happened to it.
    const ICON_MESSAGE: u32 = WM_APP + 1;
    /// Keyboard selection, which the shell sends as `NIN_SELECT` and `NIN_KEYSELECT`.
    const NIN_SELECT: u32 = WM_USER;
    const NIN_KEYSELECT: u32 = WM_USER + 1;
    /// A menu row's id: its place among the rows, after 0, which
    /// `TrackPopupMenu` returns for nothing picked.
    const FIRST: usize = 1;

    thread_local! {
        /// What the hidden window's procedure needs: the tray runs on the UI
        /// thread, whose message loop winit runs.
        static ICON: RefCell<Option<Icon>> = const { RefCell::new(None) };
        static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
        static HOVER: Cell<Hover> = const { Cell::new(Hover::NONE) };
    }

    /// How long the pointer moves over the icon before it's taken to stay:
    /// one on its way to another icon is gone by then.
    const STAYS: Duration = Duration::from_millis(150);
    /// How long without a move makes the next one a new visit.
    const LEFT: Duration = Duration::from_secs(1);
    /// How often a pointer that stays is told of, at most.
    const TOLD_EVERY: Duration = Duration::from_secs(2);

    /// The pointer's visit to the icon, of which the shell tells only moves.
    #[derive(Clone, Copy)]
    struct Hover {
        /// When the visit began, and its last move.
        visit: Option<(Instant, Instant)>,
        told: Option<Instant>,
    }

    impl Hover {
        const NONE: Self = Self {
            visit: None,
            told: None,
        };

        /// The pointer moved over the icon: whether to say it stays.
        fn moved(&mut self, now: Instant) -> bool {
            let since = match self.visit {
                Some((since, last)) if now.duration_since(last) < LEFT => since,
                _ => now,
            };
            self.visit = Some((since, now));
            now.duration_since(since) >= STAYS && self.tells(now)
        }

        /// Whether it's time to say so again.
        fn tells(&mut self, now: Instant) -> bool {
            let due = self
                .told
                .is_none_or(|told| now.duration_since(told) >= TOLD_EVERY);
            if due {
                self.told = Some(now);
            }
            due
        }
    }

    /// Has `HOVER` hear of the pointer, and says when it's near.
    fn hover(heard: impl FnOnce(&mut Hover, Instant) -> bool) {
        let mut hover = HOVER.get();
        let near = heard(&mut hover, Instant::now());
        HOVER.set(hover);
        if near {
            choose(Choice::Near);
        }
    }

    struct Icon {
        data: NOTIFYICONDATAW,
        /// The notification area shows it.
        added: bool,
        /// With each badge, in [`super::Badge::ALL`]'s order; null until
        /// it's first shown, as most starts show one or two.
        icons: [HICON; 4],
        /// How many pixels across they are.
        size: u32,
        shown: Shown,
        chosen: super::Chosen,
    }

    pub struct Tray {
        window: HWND,
    }

    impl Tray {
        pub fn start(chosen: super::Chosen) -> Option<Self> {
            // SAFETY: plain Win32 calls on the UI thread; every pointer passed
            // lives across the call, and the window and icons are released in
            // `drop`.
            unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let class = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: instance,
                    lpszClassName: w!("BACKCORDTray"),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&class);
                // A hidden top-level window rather than a message-only one,
                // which wouldn't hear that Explorer restarted.
                let window = CreateWindowExW(
                    0,
                    w!("BACKCORDTray"),
                    w!("BACKCORD"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if window.is_null() {
                    tracing::warn!("could not make the tray icon's window");
                    return None;
                }
                TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
                let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 256) as u32;
                let mut icons = [std::ptr::null_mut(); super::Badge::ALL.len()];
                icons[super::Badge::None.index()] = icon(size, super::Badge::None);
                let mut data = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: window,
                    uID: 1,
                    uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                    uCallbackMessage: ICON_MESSAGE,
                    hIcon: icons[0],
                    ..std::mem::zeroed()
                };
                for (place, unit) in data.szTip.iter_mut().zip("BACKCORD".encode_utf16()) {
                    *place = unit;
                }
                let added = notify(NIM_ADD, &data);
                if !added {
                    tracing::info!("no notification area; closing the window quits BACKCORD");
                }
                ICON.set(Some(Icon {
                    data,
                    added,
                    icons,
                    size,
                    shown: Shown::default(),
                    chosen,
                }));
                Some(Self { window })
            }
        }

        pub fn available(&self) -> bool {
            ICON.with_borrow(|icon| icon.as_ref().is_some_and(|icon| icon.added))
        }

        pub fn show(&self, shown: Shown) {
            let data = ICON.with_borrow_mut(|icon| {
                let icon = icon.as_mut()?;
                icon.shown = shown;
                let badge = super::Badge::of(shown);
                let picture = &mut icon.icons[badge.index()];
                if picture.is_null() {
                    *picture = self::icon(icon.size, badge);
                }
                icon.data.hIcon = *picture;
                Some(icon.data)
            });
            let Some(data) = data else { return };
            // Added now if it couldn't be before, as while Explorer was busy
            // at sign-in.
            let added = notify(NIM_MODIFY, &data) || notify(NIM_ADD, &data);
            let came = ICON.with_borrow_mut(|icon| {
                icon.as_mut()
                    .is_some_and(|icon| !std::mem::replace(&mut icon.added, added) && added)
            });
            if came {
                choose(Choice::Available);
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            if let Some(icon) = ICON.take() {
                notify(NIM_DELETE, &icon.data);
                for picture in icon.icons.into_iter().filter(|made| !made.is_null()) {
                    // SAFETY: the pictures are this tray's, and no longer shown.
                    unsafe { DestroyIcon(picture) };
                }
            }
            // SAFETY: the window is this tray's, on this thread.
            unsafe { DestroyWindow(self.window) };
        }
    }

    /// Tells the notification area about the icon. Not while `ICON` is
    /// borrowed: waiting on Explorer, the thread can run the window procedure.
    fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
        // SAFETY: the data names this tray's live window and icon.
        unsafe { Shell_NotifyIconW(message, data) != 0 }
    }

    /// Puts the icon back where Explorer says the taskbar was made: whether
    /// it's there. One still there can't be added, and was taken for gone:
    /// the window opened by itself, and closing it quit BACKCORD.
    fn put_back(mut notify: impl FnMut(NOTIFY_ICON_MESSAGE) -> bool) -> bool {
        notify(NIM_ADD) || notify(NIM_MODIFY)
    }

    /// The logo with its badge as an icon.
    fn icon(size: u32, badge: super::Badge) -> HICON {
        super::logo(size, badge).map_or(std::ptr::null_mut(), |pixels| crate::icon::hicon(&pixels))
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == ICON_MESSAGE {
            match lparam as u32 {
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => choose(Choice::Open),
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(window),
                WM_MOUSEMOVE => hover(Hover::moved),
                // Open comes as the button goes up.
                WM_LBUTTONDOWN => hover(Hover::tells),
                _ => {}
            }
            return 0;
        }
        // Explorer started again, with an empty notification area, or the main
        // display's scale changed, with the icon still in it.
        if message == TASKBAR_CREATED.get() && message != 0 {
            if let Some(data) = ICON.with_borrow(|icon| icon.as_ref().map(|icon| icon.data)) {
                let added = put_back(|how| notify(how, &data));
                ICON.with_borrow_mut(|icon| {
                    if let Some(icon) = icon {
                        icon.added = added;
                    }
                });
            }
            choose(Choice::Available);
            return 0;
        }
        // SAFETY: the default for every other message.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    fn choose(choice: Choice) {
        // Not while `ICON` is borrowed: the choice may come back to it.
        if let Some(chosen) = ICON.with_borrow(|icon| icon.as_ref().map(|icon| icon.chosen.clone()))
        {
            chosen(choice);
        }
    }

    /// The icon's menu, at the pointer.
    fn menu(window: HWND) {
        let shown = ICON.with_borrow(|icon| icon.as_ref().map(|icon| icon.shown));
        let rows = super::menu(shown.unwrap_or_default());
        // SAFETY: the menu is made, shown and destroyed here, for a window of
        // this thread; each label lives across its call.
        let picked = unsafe {
            let menu = CreatePopupMenu();
            for (place, row) in rows.iter().enumerate() {
                match row {
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()),
                    Some((label, _, ticked)) => {
                        let label: Vec<u16> = label.encode_utf16().chain([0]).collect();
                        let flags = if *ticked {
                            MF_STRING | MF_CHECKED
                        } else {
                            MF_STRING
                        };
                        AppendMenuW(menu, flags, FIRST + place, label.as_ptr())
                    }
                };
            }
            SetMenuDefaultItem(menu, FIRST as u32, 0);
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without this the menu stays open when clicking elsewhere.
            SetForegroundWindow(window);
            let picked = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                at.x,
                at.y,
                0,
                window,
                std::ptr::null(),
            );
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            picked as usize
        };
        if let Some(Some((_, choice, _))) = picked.checked_sub(FIRST).and_then(|at| rows.get(at)) {
            choose(*choice);
        }
    }

    #[cfg(test)]
    mod tests {
        use std::time::{Duration, Instant};

        use super::{Hover, NIM_ADD, NIM_MODIFY, put_back};

        #[test]
        fn only_a_pointer_that_stays_on_the_icon_is_near() {
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            let mut hover = Hover::NONE;
            // On its way over it, twice.
            for ms in [0, 40, 90, 5000, 5060, 5120] {
                assert!(!hover.moved(at(ms)), "at {ms}");
            }
            assert!(hover.moved(at(5200)), "it stays");
            assert!(!hover.moved(at(5300)), "told already");
            assert!(!hover.tells(at(5400)), "pressed right after");
            assert!(!hover.moved(at(6000)) && !hover.moved(at(6800)));
            assert!(hover.moved(at(7250)), "still there");
            // Pressed at once, it's near at once.
            let mut pressed = Hover::NONE;
            assert!(pressed.tells(start));
        }

        #[test]
        fn an_icon_still_there_as_the_taskbar_is_made_isnt_taken_for_gone() {
            // As Windows answers: it adds none twice, and changes none gone.
            let area = |there: bool| {
                move |how| match how {
                    NIM_ADD => !there,
                    NIM_MODIFY => there,
                    _ => false,
                }
            };
            assert!(put_back(area(true)), "a scale changed");
            assert!(put_back(area(false)), "Explorer started again");
            assert!(!put_back(|_| false), "no notification area");
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod none {
    use super::{Choice, Shown};

    pub struct Tray;

    impl Tray {
        pub fn start(_: super::Chosen) -> Option<Self> {
            None
        }

        pub fn available(&self) -> bool {
            false
        }

        pub fn show(&self, _: Shown) {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_menu_offers_the_status_and_ticks_mute_and_deafen() {
        use super::{Choice, Shown, Status};
        let picked = |shown| -> Vec<Choice> {
            super::menu(shown)
                .into_iter()
                .flatten()
                .map(|(_, choice, _)| choice)
                .collect()
        };
        assert_eq!(
            picked(Shown::default()),
            [
                Choice::Open,
                Choice::Mute,
                Choice::Deafen,
                Choice::Sounds,
                Choice::Settings,
                Choice::Quit
            ]
        );
        let rows = super::menu(Shown {
            call: true,
            muted: true,
            sounds_off: true,
            updates: true,
            status: Some(Status::Idle),
            ..Shown::default()
        });
        let ticked: Vec<Choice> = rows
            .iter()
            .flatten()
            .filter(|row| row.2)
            .map(|row| row.1)
            .collect();
        assert_eq!(
            ticked,
            [Choice::Status(Status::Idle), Choice::Mute, Choice::Sounds]
        );
        assert!(rows.iter().flatten().any(|row| row.1 == Choice::Disconnect));
        assert!(rows.iter().flatten().any(|row| row.1 == Choice::Updates));
    }

    #[test]
    fn the_logo_is_drawn_and_unread_adds_a_red_dot() {
        use super::Badge;
        let plain = super::logo(32, Badge::None).unwrap();
        let unread = super::logo(32, Badge::Unread).unwrap();
        assert_eq!((plain.width, plain.height), (32, 32));
        let red = |pixel: &[u8]| pixel == [0xf0, 0x54, 0x5e, 255];
        assert!(plain.pixels.chunks_exact(4).any(|pixel| pixel[3] == 255));
        assert!(!plain.pixels.chunks_exact(4).any(red));
        // The dot is in the bottom-right corner.
        let corner = (24 * 32 + 24) * 4;
        assert!(red(&unread.pixels[corner..corner + 4]));
    }

    #[test]
    fn muted_and_deafened_draw_their_own_badge_over_the_unread_dot() {
        use super::{Badge, Shown};
        let badge = |muted, deafened| {
            Badge::of(Shown {
                unread: true,
                muted,
                deafened,
                ..Shown::default()
            })
        };
        assert_eq!(badge(false, false), Badge::Unread);
        assert_eq!(badge(true, false), Badge::Muted);
        assert_eq!(badge(true, true), Badge::Deafened);
        let white =
            |pixel: &[u8]| pixel[..3].iter().all(|&channel| channel > 200) && pixel[3] == 255;
        let red = |pixel: &[u8]| pixel == [0xf0, 0x54, 0x5e, 255];
        let pictures = [Badge::Muted, Badge::Deafened].map(|badge| super::logo(64, badge).unwrap());
        for picture in &pictures {
            // A red disc in the corner, with the white glyph inside it.
            let corner: Vec<&[u8]> = picture
                .pixels
                .chunks_exact(4)
                .enumerate()
                .filter(|(index, _)| index % 64 >= 32 && index / 64 >= 32)
                .map(|(_, pixel)| pixel)
                .collect();
            assert!(corner.iter().any(|pixel| red(pixel)));
            assert!(corner.iter().any(|pixel| white(pixel)));
        }
        assert_ne!(pictures[0].pixels, pictures[1].pixels);
    }
}
