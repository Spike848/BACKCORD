//! The window's desktop (`backcord_iced::Desktop`), made of this crate's
//! desktop modules: the tray (`tray`), notifications (`notify`), the single
//! instance (`instance`), starting at sign-in (`autostart`), Discord's links
//! (`protocol`), copied pictures (`copy`), pasted files and pictures
//! (`paste`), keybinds (`keybinds`), the window's icon (`icon`), the
//! taskbar's unread badge (`taskbar_badge`), files
//! dragged over it on Wayland (`drop`), its place on Windows
//! (`window_place`) and updates (`update`).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

use backcord_core::{chat::Alert, runtime::BackgroundRuntime};
use backcord_iced::{
    Earlier, Heard, Leaving, Offered, PastedFiles, Tell, TrayChoice, UpdateChoices, UpdateStatus,
    UpdatesShown,
};

use crate::{
    keybinds, paste,
    update::{
        self, Outcome, Release, Version, go_back,
        install::{self, Prepared, Progress, Stage},
    },
};

/// What the window asks of the desktop, for one start of BACKCORD.
pub struct Shell {
    runtime: Arc<BackgroundRuntime>,
    /// The preview offers neither starting at sign-in nor Discord's links.
    preview: bool,
    instance: Mutex<crate::instance::Instance>,
    tell: OnceLock<Tell>,
    updates: Arc<Mutex<Updating>>,
    /// Where pasted pictures are saved, until BACKCORD closes.
    pasted: Arc<Mutex<Option<Pasted>>>,
}

/// What the last look at the releases found, and an update under way. The
/// tasks write their results here.
#[derive(Default)]
struct Updating {
    /// The releases GitHub listed, or why it couldn't.
    found: Option<Result<Vec<Release>, String>>,
    /// Why the last look failed, while `found` keeps an earlier one's list.
    look_error: String,
    checking: bool,
    /// The last look's task and the last update's: dropping one stops it,
    /// and a finished one is replaced by the next.
    look: Option<backcord_core::runtime::BackgroundTask<()>>,
    install: Option<backcord_core::runtime::BackgroundTask<()>>,
    installing: Option<Installing>,
    install_error: String,
    /// An update that is ready for `main` to finish once the window closes.
    prepared: Option<Prepared>,
    /// The release installing or prepared is an earlier one, gone back to.
    going_back: bool,
}

/// An update being downloaded.
struct Installing {
    progress: Arc<Progress>,
    /// The half-downloaded file, removed when the update is cancelled.
    part: PathBuf,
}

impl Updating {
    /// Takes what a look found. One that failed leaves the releases an
    /// earlier one listed, so an update offered then is still offered.
    fn looked(&mut self, found: Result<Vec<Release>, String>) {
        self.look_error.clear();
        match found {
            Err(why) if matches!(self.found, Some(Ok(_))) => self.look_error = why,
            found => self.found = Some(found),
        }
    }
}

impl Shell {
    pub fn new(
        runtime: Arc<BackgroundRuntime>,
        preview: bool,
        instance: crate::instance::Instance,
    ) -> Arc<Self> {
        backcord_core::backcord_discord::threads::on_its_own("backcord-tidy-pasted", || {
            tidy_pasted(&std::env::temp_dir(), std::time::SystemTime::now());
        });
        Arc::new(Self {
            runtime,
            preview,
            instance: Mutex::new(instance),
            tell: OnceLock::new(),
            updates: Arc::default(),
            pasted: Arc::default(),
        })
    }

    /// The window closed for good: pasted pictures go, but for those of a
    /// message the next start sends. The window keeps this shell until the
    /// process ends, so nothing drops them.
    pub fn closed(&self) {
        if let Ok(mut pasted) = self.pasted.lock()
            && let Some(pasted) = pasted.take()
        {
            pasted.close(backcord_core::discord_text::waits_in);
        }
    }

    /// Lets go of the folder, before a restart or an update starts the next
    /// BACKCORD: holding it, the next would hand itself to this one, which
    /// is ending.
    pub fn release_instance(&self) {
        drop(std::mem::take(
            &mut *self
                .instance
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        ));
    }

    /// The update downloaded and checked, for `main` to finish, and this
    /// version's tag, for the next one to go back to: none when it's this
    /// one that's gone back from.
    pub fn take_prepared(&self) -> Option<(Prepared, Option<String>)> {
        let mut updating = self.lock_updates();
        let left =
            (!updating.going_back).then(|| format!("v{}", crate::build_info::current().version()));
        updating.prepared.take().map(|prepared| (prepared, left))
    }

    fn lock_updates(&self) -> std::sync::MutexGuard<'_, Updating> {
        self.updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn tell(&self, heard: Heard) {
        if let Some(tell) = self.tell.get() {
            tell(heard);
        }
    }
}

/// The tray, as `tray::Tray`.
struct Tray(crate::tray::Tray);

impl backcord_iced::Tray for Tray {
    fn available(&self) -> bool {
        self.0.available()
    }

    fn show(&self, shown: backcord_iced::TrayShown) {
        self.0.show(shown);
    }
}

struct Notifier(crate::notify::Notifier);

impl backcord_iced::Notifier for Notifier {
    fn show(&self, alert: Alert, text: bool, long: bool) {
        self.0.show(alert, crate::notify::Style { text, long });
    }

    fn read(&self, room: &str) {
        self.0.read(room);
    }

    fn rung(&self, room: &str) {
        self.0.rung(room);
    }

    fn clear(&self) {
        self.0.clear();
    }
}

impl backcord_iced::Desktop for Shell {
    fn app_id(&self) -> &'static str {
        crate::APP_ID
    }

    fn start(&self, tell: Tell) {
        let _ = self.tell.set(tell.clone());
        #[cfg(windows)]
        crate::session_end::tell(tell.clone());
        self.instance
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .listen(move |launch| {
                tell(Heard::Launched {
                    token: launch.token,
                    link: launch.link,
                });
            });
    }

    fn tray(&self, tell: Tell) -> Option<Box<dyn backcord_iced::Tray>> {
        let tray = crate::tray::Tray::start(Arc::new(move |choice| {
            tell(Heard::Tray(match choice {
                crate::tray::Choice::Open => TrayChoice::Open,
                crate::tray::Choice::Disconnect => TrayChoice::Disconnect,
                crate::tray::Choice::Quit => TrayChoice::Quit,
                crate::tray::Choice::Available => TrayChoice::Available,
                crate::tray::Choice::Mute => TrayChoice::Mute,
                crate::tray::Choice::Deafen => TrayChoice::Deafen,
                crate::tray::Choice::Sounds => TrayChoice::Sounds,
                crate::tray::Choice::Settings => TrayChoice::Settings,
                crate::tray::Choice::Updates => TrayChoice::Updates,
                crate::tray::Choice::Status(status) => TrayChoice::Status(status),
                crate::tray::Choice::Near => TrayChoice::Near,
            }));
        }))?;
        Some(Box::new(Tray(tray)))
    }

    fn tray_token(&self) -> Option<String> {
        crate::tray::take_activation_token()
    }

    fn taskbar_badge(&self, count: u64) {
        crate::taskbar_badge::show(count);
    }

    fn thumbar(&self, shown: Option<backcord_iced::Thumbar>) {
        crate::taskbar_call_buttons::show(shown);
    }

    #[cfg(windows)]
    fn notifications_off(&self) -> bool {
        crate::notify::turned_off()
    }

    #[cfg(windows)]
    fn jump_list(&self, list: backcord_iced::JumpList) {
        // The sample conversations are no places to go back to.
        if !self.preview {
            crate::jump_list::show(list);
        }
    }

    #[cfg(windows)]
    fn reader_listens(&self) -> bool {
        crate::screen_reader::listens()
    }

    #[cfg(windows)]
    fn tell_reader(&self, words: &str, latest: bool) {
        crate::screen_reader::say(words, latest);
    }

    fn keep_awake(&self, wanted: Option<bool>) {
        crate::sysplus_awake::set(wanted);
    }

    fn display_rate(&self) -> Option<u32> {
        display_rate()
    }

    fn access(&self) -> backcord_iced::SystemAccess {
        system_access()
    }

    fn dark_apps(&self) -> Option<bool> {
        dark_apps()
    }

    fn notifier(&self, root: &Path, tell: Tell) -> Option<Box<dyn backcord_iced::Notifier>> {
        let notifier = crate::notify::Notifier::start(
            Arc::new(move |click| {
                tell(match click {
                    crate::notify::Click::Open(room) => Heard::Opened(room),
                    crate::notify::Click::Reply { room, text } => Heard::Replied { room, text },
                    crate::notify::Click::Friend { user, accept } => {
                        Heard::FriendRequest { user, accept }
                    }
                    crate::notify::Click::MarkRead(room) => Heard::MarkRead(room),
                    crate::notify::Click::MuteHour(room) => Heard::MuteHour(room),
                    crate::notify::Click::Call { room, answer } => Heard::Call { room, answer },
                });
            }),
            root,
        );
        Some(Box::new(Notifier(notifier)))
    }

    fn activate(&self, window: &dyn backcord_iced::Window, token: &str) {
        #[cfg(target_os = "linux")]
        crate::instance::activate(window, token);
        #[cfg(not(target_os = "linux"))]
        let _ = (window, token);
    }

    fn pointer(
        &self,
        window: &dyn backcord_iced::Window,
        scale: f64,
    ) -> Option<Box<dyn backcord_iced::PointerAt>> {
        crate::drop::Pointer::of(window, scale)
            .map(|pointer| Box::new(pointer) as Box<dyn backcord_iced::PointerAt>)
    }

    fn decorate(&self, window: &dyn backcord_iced::Window, tell: Tell) {
        #[cfg(windows)]
        if let Ok(handle) = window.window_handle()
            && let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            crate::icon::set_on(handle.hwnd.get());
            crate::taskbar_badge::attach(handle.hwnd.get() as _);
            let heard = tell.clone();
            crate::taskbar_call_buttons::attach(
                handle.hwnd.get() as _,
                Arc::new(move |button| heard(Heard::Thumbar(button))),
            );
            crate::screen_reader::attach(handle.hwnd.get());
            let heard = tell.clone();
            crate::system_settings::attach(
                handle.hwnd.get() as _,
                Arc::new(move || heard(Heard::System)),
            );
            crate::window_unseen::attach(handle.hwnd.get() as _, tell.clone());
            crate::window_minimize::attach(handle.hwnd.get() as _);
            // What changed while no window was there to hear it.
            tell(Heard::System);
        }
        #[cfg(target_os = "linux")]
        watch_wayland_drops(window, tell);
        #[cfg(not(target_os = "linux"))]
        let _ = tell;
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = window;
    }

    fn window_material(
        &self,
        window: &dyn backcord_iced::Window,
        material: u8,
        dark: bool,
        own_title_bar: bool,
    ) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::window_material::set(window, material, dark, own_title_bar);
        }
        #[cfg(not(windows))]
        let _ = (window, material, dark, own_title_bar);
    }

    fn round_window(
        &self,
        window: &dyn backcord_iced::Window,
        corners: Option<u8>,
        own_title_bar: bool,
    ) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            use windows_sys::Win32::Graphics::Dwm::{
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND,
                DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
            };
            // Without its frame Windows 11 leaves the window square, and
            // it rounds none where its rounding is turned off: a region
            // cuts the corners to any radius there (src/window_corners.rs),
            // with Windows' own rounding off so they aren't rounded twice.
            // With its frame, Windows 11 rounds it by one of three:
            // square, small (4 px) or round (8 px), antialiased.
            let preference = match (corners, own_title_bar) {
                (None, _) => DWMWCP_DEFAULT,
                (Some(_), true) | (Some(0..=1), false) => DWMWCP_DONOTROUND,
                (Some(2..=5), false) => DWMWCP_ROUNDSMALL,
                (Some(_), false) => DWMWCP_ROUND,
            };
            crate::window_corners::round(window, corners.filter(|_| own_title_bar));
            // SAFETY: the handle is the window's, alive while iced runs
            // this; the attribute is read from the i32 passed, of its size.
            let result = unsafe {
                DwmSetWindowAttribute(
                    window,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&raw const preference).cast(),
                    std::mem::size_of_val(&preference) as u32,
                )
            };
            // Before Windows 11 there's no such attribute: square, as
            // Windows 10 draws every window.
            if result != 0 {
                tracing::debug!(result, "Windows did not take the window's corners");
            }
        }
        #[cfg(not(windows))]
        let _ = (window, corners, own_title_bar);
    }

    fn window_place(&self, window: &dyn backcord_iced::Window) -> Option<[i32; 2]> {
        #[cfg(windows)]
        {
            crate::window_place::read(win32(window)?)
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            None
        }
    }

    fn put_window(&self, window: &dyn backcord_iced::Window, at: [i32; 2]) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::window_place::put(window, at);
        }
        #[cfg(not(windows))]
        let _ = (window, at);
    }

    fn fits_windows(&self) -> bool {
        cfg!(windows)
    }

    #[cfg(windows)]
    fn double_click_time(&self) -> std::time::Duration {
        // SAFETY: only reads the mouse's setting.
        let millis =
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
        std::time::Duration::from_millis(millis.into())
    }

    fn covers_screens(&self) -> bool {
        cfg!(windows)
    }

    fn screen_place(
        &self,
        window: &dyn backcord_iced::Window,
    ) -> Option<backcord_iced::ScreenPlace> {
        #[cfg(windows)]
        {
            crate::full_screen::place(win32(window)?)
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            None
        }
    }

    fn cover_screen(&self, window: &dyn backcord_iced::Window, softly: bool) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::cover(window, softly);
        }
        #[cfg(not(windows))]
        let _ = (window, softly);
    }

    fn leave_screen(&self, window: &dyn backcord_iced::Window, softly: bool) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::leave(window, softly);
        }
        #[cfg(not(windows))]
        let _ = (window, softly);
    }

    fn uncover_screen(&self, window: &dyn backcord_iced::Window) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::uncover(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    fn lift_curtain(&self) -> bool {
        #[cfg(windows)]
        {
            crate::full_screen::lift()
        }
        #[cfg(not(windows))]
        false
    }

    fn window_comes(&self, window: &dyn backcord_iced::Window) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::comes(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    fn window_came(&self, window: &dyn backcord_iced::Window) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::came(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    fn window_goes(&self, window: &dyn backcord_iced::Window) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::full_screen::goes(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    fn hide_curtain(&self, hidden: bool) {
        #[cfg(windows)]
        crate::full_screen::hide(hidden);
        #[cfg(not(windows))]
        let _ = hidden;
    }

    fn shut_curtain(&self, shut: bool) {
        #[cfg(windows)]
        crate::full_screen::shut(shut);
        #[cfg(not(windows))]
        let _ = shut;
    }

    fn minimize_window(&self, window: &dyn backcord_iced::Window, minimized: bool) -> bool {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::window_minimize::minimize(window, minimized);
            return true;
        }
        let _ = (window, minimized);
        false
    }

    fn toggle_maximize_window(&self, window: &dyn backcord_iced::Window) -> bool {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::window_minimize::toggle_maximize(window);
            return true;
        }
        let _ = window;
        false
    }

    fn fit_window(&self, window: &dyn backcord_iced::Window) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::window_place::fit(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    #[cfg(windows)]
    fn monitors(&self) -> usize {
        crate::window_place::monitors()
    }

    #[cfg(windows)]
    fn to_other_monitor(&self, window: &dyn backcord_iced::Window) {
        if let Some(window) = win32(window) {
            crate::window_place::to_other_monitor(window);
        }
    }

    #[cfg(windows)]
    fn release_mouse(&self) {
        crate::window_place::release_mouse();
    }

    #[cfg(windows)]
    fn mouse_held(&self) -> bool {
        crate::window_place::mouse_held()
    }

    fn hide_from_capture(&self, window: &dyn backcord_iced::Window, hidden: bool) -> bool {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
                WDA_NONE,
            };
            let affinity = if hidden {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            };
            // SAFETY: the handle is the window's, alive while iced runs
            // this; it only says whether captures show the window, as
            // Electron's setContentProtection does.
            let set = unsafe { SetWindowDisplayAffinity(window, affinity) } != 0;
            let mut now = WDA_NONE;
            // SAFETY: the same handle, and `now` outlives the call.
            let read = unsafe { GetWindowDisplayAffinity(window, &mut now) } != 0;
            // Windows before 10's 2004 may keep another that captures show
            // as black, which hides it as well.
            let done = set && read && (now != WDA_NONE) == hidden;
            if !done {
                tracing::warn!(hidden, "captures don't show a window as asked");
            }
            // The web player over it is a window of its own.
            crate::web_video::follow_capture(window);
            return done;
        }
        #[cfg(not(windows))]
        let _ = (window, hidden);
        false
    }

    fn hold_overlay(&self, window: &dyn backcord_iced::Window, right: bool, bottom: bool) {
        #[cfg(windows)]
        if let Some(window) = win32(window) {
            crate::overlay_window::hold(window, right, bottom);
        }
        #[cfg(not(windows))]
        let _ = (window, right, bottom);
    }

    fn overlay_hidden_by_full_screen(&self) -> bool {
        #[cfg(windows)]
        {
            crate::overlay_window::hidden_by_full_screen()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn monitor_scale(&self, window: &dyn backcord_iced::Window) -> Option<f32> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::{
                Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
                UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            };
            let handle = window.window_handle().ok()?;
            let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return None;
            };
            let (mut x, mut y) = (0, 0);
            // SAFETY: the handle is the window's, alive while iced runs this;
            // these only read which monitor it's on and that monitor's DPI,
            // as winit's MonitorHandle::scale_factor does.
            let read = unsafe {
                let monitor = MonitorFromWindow(handle.hwnd.get() as _, MONITOR_DEFAULTTONEAREST);
                GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)
            };
            (read == 0 && x > 0).then(|| x as f32 / 96.)
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            None
        }
    }

    fn window_icon(&self) -> Option<(Vec<u8>, u32, u32)> {
        #[cfg(target_os = "linux")]
        {
            let icon = crate::icon::window_icon()?;
            Some((icon.pixels, icon.width, icon.height))
        }
        #[cfg(not(target_os = "linux"))]
        None
    }

    fn autostart(&self) -> Option<bool> {
        (crate::autostart::SUPPORTED && !self.preview).then(crate::autostart::enabled)
    }

    fn set_autostart(&self, on: bool) -> Result<(), String> {
        crate::autostart::set(on).map_err(|error| error.to_string())
    }

    fn copy_picture(&self, bytes: Vec<u8>) {
        crate::copy::picture(bytes);
    }

    fn copy_secret(&self, text: &str) -> bool {
        crate::copy::secret(text)
    }

    fn release_memory(&self) {
        release_memory();
    }

    fn paste_reader(&self) -> Option<backcord_iced::PasteReader> {
        let pasted = self.pasted.clone();
        Some(Box::new(move || pasted_files(&pasted)))
    }

    fn watch_keybinds(
        &self,
        watched: Vec<keybinds::Watched>,
        runtime: &BackgroundRuntime,
        toggled: backcord_iced::Toggled,
        told: Box<dyn Fn(keybinds::Status) + Send + Sync>,
    ) -> Option<Box<dyn std::any::Any>> {
        if watched.is_empty() {
            return None;
        }
        let watcher = keybinds::Watcher::start(watched, runtime, toggled, move |status| {
            tracing::info!(note = status.page_note(), "keybinds");
            told(status);
        });
        Some(Box::new(watcher))
    }

    fn pause_keybinds(&self, paused: bool) {
        keybinds::pause(paused);
    }

    fn window_key(&self, scancode: Option<u32>, pressed: bool) {
        keybinds::window_key(scancode, pressed);
    }

    fn updates(&self) -> Option<&dyn backcord_iced::Updates> {
        Some(self)
    }

    fn programs(&self) -> Option<backcord_iced::Programs> {
        crate::other_program::programs().filter(|_| !self.preview)
    }

    /// WebView2 on Windows; elsewhere the page opens in the browser, as
    /// no web view comes with BACKCORD there.
    fn web_videos(&self) -> bool {
        cfg!(windows)
    }

    fn open_web_video(
        &self,
        window: &dyn backcord_iced::Window,
        page: backcord_iced::WebPage,
    ) -> bool {
        #[cfg(windows)]
        {
            crate::web_video::open(window, page)
        }
        #[cfg(not(windows))]
        {
            let _ = (window, page);
            false
        }
    }

    fn place_web_video(&self, place: Option<backcord_iced::WebPlace>) {
        #[cfg(windows)]
        crate::web_video::place(place);
        #[cfg(not(windows))]
        let _ = place;
    }

    fn close_web_video(&self) {
        #[cfg(windows)]
        crate::web_video::close();
    }

    fn activities(&self) -> bool {
        cfg!(windows)
    }

    fn open_activity(
        &self,
        window: &dyn backcord_iced::Window,
        page: backcord_iced::ActivityPage,
    ) -> bool {
        #[cfg(windows)]
        {
            crate::activity_window::open(window, page)
        }
        #[cfg(not(windows))]
        {
            let _ = (window, page);
            false
        }
    }

    fn close_activity(&self) {
        #[cfg(windows)]
        crate::activity_window::close();
    }

    fn open_captcha(&self, url: &str, folder: std::path::PathBuf) -> bool {
        #[cfg(windows)]
        {
            crate::captcha_window::open(url, folder, backcord_iced::open_in_browser)
        }
        #[cfg(not(windows))]
        {
            let _ = (url, folder);
            false
        }
    }

    fn web_video_pointed(&self) -> bool {
        #[cfg(windows)]
        {
            crate::web_video::pointed()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// The main display's refresh rate, as Windows has it set.
#[cfg(windows)]
fn display_rate() -> Option<u32> {
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    // SAFETY: a zeroed DEVMODEW, its size set, is what the call fills.
    let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    // SAFETY: no device name means the main display; `mode` lives
    // through the call.
    let found = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) };
    (found != 0).then_some(mode.dmDisplayFrequency)
}

#[cfg(not(windows))]
fn display_rate() -> Option<u32> {
    None
}

/// Windows' "Animation effects" off, a contrast theme on, and its text's
/// size.
#[cfg(windows)]
fn system_access() -> backcord_iced::SystemAccess {
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
        },
    };
    let mut animated: i32 = 1;
    // SAFETY: a zeroed HIGHCONTRASTW, its size set, is what the call fills.
    let mut contrast: HIGHCONTRASTW = unsafe { std::mem::zeroed() };
    contrast.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
    // SAFETY: each call writes only the value handed to it, of the size
    // that parameter has, and both live through it.
    let (motion_read, contrast_read) = unsafe {
        (
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0),
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            ),
        )
    };
    backcord_iced::SystemAccess {
        still: motion_read != 0 && animated == 0,
        contrast: contrast_read != 0 && contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
        text: user_number(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(0),
    }
}

#[cfg(not(windows))]
fn system_access() -> backcord_iced::SystemAccess {
    backcord_iced::SystemAccess::default()
}

/// Windows' "Choose your mode" for apps: none before Windows 10 had one,
/// or where nobody ever set it.
#[cfg(windows)]
fn dark_apps() -> Option<bool> {
    user_number(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .map(|light| light == 0)
}

/// A number Windows keeps among this person's settings in the registry.
#[cfg(windows)]
fn user_number(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let key = wide(key);
    let name = wide(name);
    let mut number = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: the key and name are NUL-terminated UTF-16 that live through
    // the call, which writes at most the `size` bytes `number` has.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut number).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(number)
}

#[cfg(not(windows))]
fn dark_apps() -> Option<bool> {
    None
}

/// The window's Win32 handle.
#[cfg(windows)]
fn win32(window: &dyn backcord_iced::Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as _),
        _ => None,
    }
}

/// Files dragged over a Wayland window, which winit doesn't follow there,
/// through a data device of the shared `drop` module's own.
#[cfg(target_os = "linux")]
fn watch_wayland_drops(window: &dyn backcord_iced::Window, tell: Tell) {
    use raw_window_handle::RawDisplayHandle;
    static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Ok(display) = window.display_handle() else {
        return;
    };
    let RawDisplayHandle::Wayland(display) = display.as_raw() else {
        return;
    };
    // One device for the seat serves every window made again.
    if WATCHING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // SAFETY: winit's display stays connected while its event loop runs,
    // which is as long as BACKCORD does.
    unsafe {
        crate::drop::wayland::watch(display.display, move |drag| {
            use backcord_iced::Drag;
            let drag = match drag {
                crate::drop::Drag::Entered => Drag::Entered,
                crate::drop::Drag::Left => Drag::Left,
                crate::drop::Drag::Dropped(files) => Drag::Dropped(files),
                crate::drop::Drag::Moved { x, y } => Drag::Moved(x, y),
            };
            tell(Heard::Drag(drag));
        });
    }
}

/// Gives back memory freed with the window: glibc's free heap on Linux; the
/// heap compacted and the working set emptied on Windows, where Task
/// Manager shows the private working set.
pub fn release_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: malloc_trim only returns free memory to the system.
        unsafe { malloc_trim(0) };
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::{
            Memory::{GetProcessHeap, HeapCompact},
            Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
        };
        // SAFETY: both act on this process's own heap and working set; -1 for
        // both sizes asks Windows to take out every page it can.
        unsafe {
            HeapCompact(GetProcessHeap(), 0);
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
    tracing::info!("memory released");
}

/// What the releases mean for this build under the layout's choices.
fn outcome(choices: &UpdateChoices, found: &[Release]) -> Option<Outcome> {
    let build = crate::build_info::current();
    let current = Version::parse(build.version())?;
    Some(update::decide(
        found,
        &current,
        build.channel(),
        choices.nightlies,
        choices.skipped.as_deref(),
    ))
}

/// Whether Update and restart is offered for `release`, and the line under it:
/// what it will do, or why this copy can't update itself. A package manager's
/// copy says so elsewhere on the page.
fn install_offer(release: &Release) -> (bool, String) {
    match install::target(release) {
        Ok(target) => {
            let megabytes = target.asset().size.div_ceil(1_000_000);
            (
                true,
                format!("{megabytes} MB. BACKCORD restarts when it's done."),
            )
        }
        Err(_) if update::source().manager().is_some() => (false, String::new()),
        Err(reason) => (false, reason),
    }
}

/// The release to go back to among `found`, or why there's none here.
fn earlier_in(choices: &UpdateChoices, found: &[Release]) -> Result<go_back::Earlier, String> {
    let build = crate::build_info::current();
    let current = Version::parse(build.version()).ok_or("This build's version doesn't read.")?;
    go_back::earlier(
        found,
        &current,
        build.channel(),
        choices.ran_before.as_deref(),
        |release| install::target(release).map(|target| target.asset().size),
    )
}

impl Shell {
    /// Downloads `release` and checks it, an update or, going `back`, an
    /// earlier one: the same way for both.
    fn start_install(
        &self,
        mut updating: std::sync::MutexGuard<'_, Updating>,
        release: Release,
        back: bool,
        keeps: bool,
    ) {
        updating.install_error.clear();
        updating.going_back = back;
        let started = install::target(&release)
            .and_then(|target| update::client().map(|client| (target, client)));
        let (target, client) = match started {
            Ok(started) => started,
            Err(why) => {
                updating.install_error = why;
                drop(updating);
                self.tell(Heard::Updates);
                return;
            }
        };
        let progress = Arc::new(Progress::default());
        let (runtime, shared, tell) = (
            self.runtime.clone(),
            self.updates.clone(),
            self.tell.get().cloned(),
        );
        let part = target.part(&progress);
        let reading = progress.clone();
        updating.install = Some(self.runtime.spawn(async move {
            // An AppImage's file is replaced as it's prepared; the others' as
            // BACKCORD ends (`trial::prepare`).
            let kept = match &target {
                install::Target::AppImage { current, .. } if keeps => Some(current.clone()),
                _ => None,
            };
            if let Some(current) = kept.clone() {
                let kept = runtime.spawn_blocking(move || update::trial::keep(&current));
                if let Ok(Err(error)) = kept.await {
                    tracing::warn!(%error, "could not keep this version to go back to");
                }
            }
            let result = install::prepare(&runtime, &client, &release, &target, reading).await;
            if let Some(current) = kept.filter(|_| result.is_err()) {
                update::trial::drop_kept(&current);
            }
            let mut updating = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            updating.installing = None;
            match result {
                Ok(prepared) => {
                    tracing::info!(?prepared, "the update is ready; restarting to finish it");
                    updating.prepared = Some(prepared);
                }
                Err(error) => {
                    tracing::warn!(%error, "the update failed");
                    updating.install_error = error;
                }
            }
            drop(updating);
            if let Some(tell) = tell {
                tell(Heard::Updates);
            }
        }));
        updating.installing = Some(Installing { progress, part });
        drop(updating);
        self.tell(Heard::Updates);
    }
}

impl backcord_iced::Updates for Shell {
    fn look(&self) {
        let mut updating = self.lock_updates();
        if updating.checking {
            return;
        }
        updating.checking = true;
        let (shared, tell) = (self.updates.clone(), self.tell.get().cloned());
        updating.look = Some(self.runtime.spawn(async move {
            let found = update::check().await;
            if let Err(error) = &found {
                tracing::warn!(%error, "could not look for a newer release");
            }
            let mut updating = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            updating.checking = false;
            updating.looked(found);
            drop(updating);
            if let Some(tell) = tell {
                tell(Heard::Updates);
            }
        }));
        drop(updating);
        self.tell(Heard::Updates);
    }

    fn installing(&self) -> bool {
        let updating = self.lock_updates();
        updating.installing.is_some() || updating.prepared.is_some()
    }

    fn shown(&self, choices: &UpdateChoices) -> UpdatesShown {
        let updating = self.lock_updates();
        let mut shown = UpdatesShown {
            manager: update::source().manager().unwrap_or_default().to_owned(),
            install_error: updating.install_error.clone(),
            installing: updating.installing.is_some() || updating.prepared.is_some(),
            can_go_back: crate::build_info::current().channel()
                != crate::build_info::Channel::Development
                && update::source().manager().is_none(),
            ..UpdatesShown::default()
        };
        shown.status = match &updating.found {
            _ if updating.checking => UpdateStatus::Checking,
            None => UpdateStatus::Idle,
            Some(Err(why)) => {
                shown.error.clone_from(why);
                UpdateStatus::Failed
            }
            Some(Ok(found)) => match outcome(choices, found) {
                None | Some(Outcome::UpToDate) if !updating.look_error.is_empty() => {
                    shown.error.clone_from(&updating.look_error);
                    UpdateStatus::Failed
                }
                None | Some(Outcome::UpToDate) => UpdateStatus::Current,
                Some(Outcome::FromSource) => UpdateStatus::Source,
                Some(Outcome::Available(release)) => {
                    let (can_install, note) = install_offer(&release);
                    shown.can_install = can_install && updating.installing.is_none();
                    shown.install_note = note;
                    shown.latest = release.tag;
                    shown.notes = release.notes;
                    UpdateStatus::Available
                }
                Some(Outcome::Skipped(release)) => {
                    shown.latest = release.tag;
                    shown.notes = release.notes;
                    UpdateStatus::Skipped
                }
            },
        };
        if let Some(installing) = &updating.installing {
            let (stage, fraction) = installing.progress.read();
            (shown.install_text, shown.install_progress) = match (stage, fraction) {
                (Stage::Starting, _) => ("Preparing…".to_owned(), -1.0),
                (Stage::Downloading, Some(done)) => {
                    (format!("Downloading {:.0}%", done * 100.0), done)
                }
                (Stage::Downloading, None) => ("Downloading".to_owned(), -1.0),
                (Stage::Testing, _) => ("Checking the update…".to_owned(), -1.0),
                (Stage::Installing, _) => ("Restarting…".to_owned(), 1.0),
            };
            shown.can_cancel = matches!(stage, Stage::Starting | Stage::Downloading);
        } else if updating.prepared.is_some() {
            // At once, or as the call going on ends.
            (shown.install_text, shown.install_progress) = (
                "The update is ready. BACKCORD restarts to finish it.".to_owned(),
                1.0,
            );
        }
        shown
    }

    fn offered(&self, choices: &UpdateChoices) -> Option<Offered> {
        let updating = self.lock_updates();
        let Some(Ok(found)) = &updating.found else {
            return None;
        };
        let (release, skipped) = match outcome(choices, found)? {
            Outcome::Available(release) => (release, false),
            Outcome::Skipped(release) => (release, true),
            Outcome::UpToDate | Outcome::FromSource => return None,
        };
        Some(Offered {
            tag: release.tag,
            page: release.page,
            skipped,
        })
    }

    fn install(&self, choices: &UpdateChoices) {
        let updating = self.lock_updates();
        if updating.installing.is_some() || updating.prepared.is_some() {
            return;
        }
        let Some(Ok(found)) = &updating.found else {
            return;
        };
        let Some(Outcome::Available(release)) = outcome(choices, found) else {
            return;
        };
        self.start_install(updating, release, false, choices.goes_back);
    }

    fn earlier(&self, choices: &UpdateChoices) -> Option<Result<Earlier, String>> {
        let updating = self.lock_updates();
        let Some(Ok(found)) = &updating.found else {
            return None;
        };
        Some(earlier_in(choices, found).map(|earlier| Earlier {
            unread: go_back::unread_by(&earlier.release.version),
            tag: earlier.release.tag,
            ran_here: earlier.ran_here,
            megabytes: earlier.size.div_ceil(1_000_000),
        }))
    }

    fn go_back(&self, tag: &str, choices: &UpdateChoices) {
        let mut updating = self.lock_updates();
        if updating.installing.is_some() || updating.prepared.is_some() {
            return;
        }
        let Some(Ok(found)) = &updating.found else {
            return;
        };
        match earlier_in(choices, found) {
            // Another look may have changed the list since the question.
            Ok(earlier) if earlier.release.tag == tag => {
                tracing::info!(tag, "going back to an earlier version, as asked");
                self.start_install(updating, earlier.release, true, false);
            }
            other => {
                updating.install_error = other
                    .err()
                    .unwrap_or_else(|| "The releases changed meanwhile. Try again.".to_owned());
                drop(updating);
                self.tell(Heard::Updates);
            }
        }
    }

    fn leaving(&self) -> Option<Leaving> {
        let updating = self.lock_updates();
        updating.prepared.as_ref()?;
        Some(Leaving {
            tag: format!("v{}", crate::build_info::current().version()),
            back: updating.going_back,
        })
    }

    fn cancel(&self) {
        let mut updating = self.lock_updates();
        let Some(installing) = &updating.installing else {
            return;
        };
        // Past the download, the new version is being tried, and goes on.
        // Checking the stage here used to race the task, whose blocking
        // rename or unpacking went on after its task was stopped; the cancel
        // and the task's next stage now settle it between them.
        if !installing.progress.cancel() {
            return;
        }
        let part = installing.part.clone();
        updating.installing = None;
        updating.install = None;
        drop(updating);
        // The download's file closes as its task stops, a moment from now.
        // It is this attempt's own, so an update started again since keeps
        // its download.
        let _ = std::thread::Builder::new()
            .name("backcord-update-cancel".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let _ = std::fs::remove_file(&part);
            });
        self.tell(Heard::Updates);
    }

    fn ready(&self) -> bool {
        self.lock_updates().prepared.is_some()
    }
}

impl backcord_iced::PointerAt for crate::drop::Pointer {
    fn at(&self) -> Option<(f64, f64)> {
        match crate::drop::Pointer::at(self)? {
            crate::drop::Drag::Moved { x, y } => Some((x, y)),
            _ => None,
        }
    }

    fn shift(&self) -> Option<bool> {
        crate::drop::Pointer::shift(self)
    }
}

/// What the folders of pasted pictures are named, before a part of their own.
const PASTED: &str = "backcord-pasted-";
/// The file in one that's locked as long as its BACKCORD runs.
const IN_USE: &str = "in-use";

/// A folder of the temporary one for the pictures pasted while BACKCORD runs.
struct Pasted {
    /// Let go of before the folder goes: fields drop in this order.
    _in_use: std::fs::File,
    folder: tempfile::TempDir,
}

impl Pasted {
    fn new(temporary: &Path) -> std::io::Result<Self> {
        let folder = tempfile::Builder::new()
            .prefix(PASTED)
            .tempdir_in(temporary)?;
        let in_use = std::fs::File::create(folder.path().join(IN_USE))?;
        in_use.lock()?;
        Ok(Self {
            _in_use: in_use,
            folder,
        })
    }

    /// Takes away the pictures but those in a folder that `waits`, which
    /// [`tidy_pasted`] sees to later.
    fn close(self, waits: impl Fn(&Path) -> bool) {
        if !waits(self.folder.path()) {
            return;
        }
        let folder = self.folder.keep();
        for picture in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = picture.path();
            if path.is_dir() && !waits(&path) {
                std::fs::remove_dir_all(path).ok();
            }
        }
    }
}

/// Takes away the pasted pictures of each BACKCORD that ended without doing
/// so, as one that was stopped or crashed: the system lets go of its lock.
/// Like the copies made to upload, they stay two days: a message with one
/// that waited to be sent goes, or can be tried again, at the next start.
/// Those a BACKCORD that closed left for one go the same way. A folder
/// without the file, as BACKCORD made them before, stays a week.
fn tidy_pasted(temporary: &Path, now: std::time::SystemTime) {
    const KEPT: std::time::Duration = std::time::Duration::from_secs(2 * 24 * 60 * 60);
    const UNMARKED: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);
    let Ok(entries) = std::fs::read_dir(temporary) else {
        return;
    };
    for entry in entries.flatten() {
        // The entry's own type: a link's target isn't looked at.
        if !entry.file_name().to_string_lossy().starts_with(PASTED)
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let folder = entry.path();
        let since = std::fs::metadata(&folder)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .unwrap_or_default();
        let left = match std::fs::File::open(folder.join(IN_USE)) {
            Ok(in_use) => since >= KEPT && in_use.try_lock().is_ok(),
            Err(error) => error.kind() == std::io::ErrorKind::NotFound && since >= UNMARKED,
        };
        if left && let Err(error) = std::fs::remove_dir_all(&folder) {
            tracing::debug!(%error, "could not remove an earlier start's pasted pictures");
        }
    }
}

/// What a paste attaches: files copied in a file manager, or a picture
/// saved as `image.<extension>` in a folder of its own under `pasted`, as in
/// Discord; none for text. Blocks while the copying app sends its data.
fn pasted_files(pasted: &Mutex<Option<Pasted>>) -> Option<PastedFiles> {
    let (files, preview) = match paste::read() {
        paste::Clipboard::Files(files) => (files, None),
        paste::Clipboard::Picture(bytes, extension) => {
            (vec![save_pasted(pasted, &bytes, extension)?], None)
        }
        paste::Clipboard::Pixels(png, preview) => {
            (vec![save_pasted(pasted, &png, "png")?], Some(preview))
        }
        paste::Clipboard::Other => return None,
    };
    Some(PastedFiles { files, preview })
}

/// Where a pasted picture was saved, as [`pasted_files`] says.
fn save_pasted(pasted: &Mutex<Option<Pasted>>, bytes: &[u8], extension: &str) -> Option<PathBuf> {
    let mut folder = pasted.lock().ok()?;
    if folder.is_none() {
        *folder = Pasted::new(&std::env::temp_dir())
            .inspect_err(
                |error| tracing::warn!(%error, "could not make a folder for pasted pictures"),
            )
            .ok();
    }
    let folder = tempfile::Builder::new()
        .prefix("")
        .tempdir_in(folder.as_ref()?.folder.path())
        .ok()?
        .keep();
    let path = folder.join(format!("image.{extension}"));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a BACKCORD that crashed had pasted goes once it's two days old;
    /// what one still running has stays, however old.
    #[test]
    fn a_crashed_start_s_pasted_pictures_go() {
        let temporary = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        let after = |days: u64| now + std::time::Duration::from_secs(days * 24 * 60 * 60);
        let running = Pasted::new(temporary.path()).unwrap();
        let kept = running.folder.path().to_path_buf();
        // Its process gone, nothing locks the file and nothing removed it.
        let crashed = temporary.path().join("backcord-pasted-crashed");
        std::fs::create_dir(&crashed).unwrap();
        std::fs::write(crashed.join(IN_USE), "").unwrap();
        std::fs::write(crashed.join("image.png"), "a picture").unwrap();
        // One made before the folders had the file, and another program's.
        let before = temporary.path().join("backcord-pasted-before");
        std::fs::create_dir(&before).unwrap();
        let other = temporary.path().join("other");
        std::fs::create_dir(&other).unwrap();

        tidy_pasted(temporary.path(), after(1));
        assert!(crashed.exists(), "a message waiting to go may have it");
        tidy_pasted(temporary.path(), after(3));
        assert!(!crashed.exists());
        assert!(kept.exists() && before.exists());
        tidy_pasted(temporary.path(), after(8));
        assert!(!before.exists());
        assert!(kept.exists() && other.exists());

        drop(running);
        assert!(!kept.exists(), "one that closes takes its own away");
    }

    /// A pasted picture of a message that waits to be sent went as BACKCORD
    /// closed, and the next start couldn't send it.
    #[test]
    fn a_pasted_picture_that_waits_to_be_sent_outlives_closing() {
        let temporary = tempfile::tempdir().unwrap();
        let pasted = Pasted::new(temporary.path()).unwrap();
        let folder = pasted.folder.path().to_path_buf();
        let (waiting, sent) = (folder.join("1"), folder.join("2"));
        for picture in [&waiting, &sent] {
            std::fs::create_dir(picture).unwrap();
            std::fs::write(picture.join("image.png"), "a picture").unwrap();
        }
        let file = waiting.join("image.png");
        pasted.close(|folder| file.starts_with(folder));
        assert!(file.exists() && !sent.exists());
        let after = std::time::SystemTime::now() + std::time::Duration::from_secs(3 * 86_400);
        tidy_pasted(temporary.path(), after);
        assert!(!folder.exists(), "its lock was let go of");

        let pasted = Pasted::new(temporary.path()).unwrap();
        let folder = pasted.folder.path().to_path_buf();
        pasted.close(|_| false);
        assert!(!folder.exists());
    }

    #[test]
    fn a_failed_look_keeps_the_releases_an_earlier_one_found() {
        let mut updating = Updating::default();
        updating.looked(Err("no network".into()));
        assert!(matches!(updating.found, Some(Err(_))), "nothing to keep");
        updating.looked(Ok(Vec::new()));
        assert!(matches!(updating.found, Some(Ok(_))));
        updating.looked(Err("no network".into()));
        assert!(matches!(updating.found, Some(Ok(_))), "still offered");
        assert_eq!(updating.look_error, "no network");
        updating.looked(Ok(Vec::new()));
        assert_eq!(updating.look_error, "");
    }
}
