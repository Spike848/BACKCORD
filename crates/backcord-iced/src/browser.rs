//! Opens web pages in the browser people chose (Hardening's Open links
//! in, or the system's), and BACKCORD's folders in the file manager. On the
//! private test display, and in tests, no page opens: the host's browser
//! would show it. Every link BACKCORD opens comes here, so Hardening's
//! Block unsafe links refuses here, with a notice the window shows.

use std::{path::PathBuf, sync::Mutex};

/// Hardening's Open links in: the browser's name and program; none for
/// the system's.
static CHOSEN: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Why the last link wasn't opened, until the window shows it.
static REFUSED: Mutex<Option<String>> = Mutex::new(None);

/// `text` fit to go in a web address: each byte but letters, digits and
/// `-._~` (RFC 3986's unreserved) as `%XX`.
pub fn url_part(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").ok();
        }
    }
    out
}

/// Opens links in this browser from now on; none for the system's.
pub fn choose(browser: Option<(String, PathBuf)>) {
    *CHOSEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = browser;
}

/// Says why a page wasn't opened.
pub(crate) fn refuse(why: String) {
    tracing::warn!(why, "refused to open a link");
    *REFUSED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(why);
}

/// Whether a refused link's notice waits to be shown.
pub fn refusal_waiting() -> bool {
    REFUSED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_some()
}

/// Why the last link wasn't opened, once.
pub fn take_refusal() -> Option<String> {
    REFUSED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
}

/// Opens `page` in the browser chosen, and logs why if it couldn't. A link
/// Block unsafe links keeps out, or one for a browser no longer installed,
/// isn't opened, and says why.
pub fn open(page: &str) {
    if let Some(why) =
        backcord_core::hardening::link_refusal(page, backcord_core::hardening::block_unsafe_links())
    {
        return refuse(backcord_iced_kit::i18n::tr(why).to_owned());
    }
    // An app link goes as its page on discord.com: Windows would hand it
    // back to BACKCORD, again and again.
    let Some(page) = backcord_core::discord::page_of(page) else {
        return refuse(backcord_iced_kit::i18n::tr("The link names no page to open.").to_owned());
    };
    let page = page.as_str();
    let chosen = CHOSEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    // A browser chosen that's gone: the link stays closed rather than going
    // to another.
    if let Some((name, path)) = &chosen
        && !path.is_file()
    {
        return refuse(backcord_iced_kit::i18n::t(format!(
            "{name} isn't installed any more, so the link wasn't opened. Choose another browser in Security › Advanced protection."
        )));
    }
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        tracing::info!(page, "not opening a page from the test display");
        return;
    }
    let web = page
        .get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("http://"))
        || page
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case("https://"));
    if let Some((name, path)) = chosen.filter(|_| web) {
        let mut command = std::process::Command::new(&path);
        command
            .arg(page)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(all(unix, not(target_os = "macos")))]
        command.env_remove("LD_LIBRARY_PATH");
        match command.spawn() {
            Ok(child) => reap(child),
            Err(error) => refuse(backcord_iced_kit::i18n::t(format!(
                "{name} couldn't open the link: {error}"
            ))),
        }
        return;
    }
    // Mail and other apps' links go to what the system opens them with.
    #[cfg(windows)]
    if !web {
        backcord_core::system_program::open_link(page);
        return;
    }
    // Open in App: Spotify's and Steam's pages in their apps, on Windows.
    #[cfg(windows)]
    if backcord_core::extras::open_in_app()
        && let Some(uri) = backcord_core::links::app_uri(page)
    {
        backcord_core::system_program::open_link(&uri);
        return;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    match xdg_open(page.as_ref()) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return tracing::warn!(%error, "could not open a page in the browser"),
        Ok(()) => return,
    }
    if let Err(error) = webbrowser::open(page) {
        tracing::warn!(%error, "could not open a page in the browser");
    }
}

/// Opens Windows' sound settings (`ms-settings:sound`), where a microphone
/// is muted or turned up; elsewhere there's none to open.
pub fn open_sound_settings() {
    open_system_settings("ms-settings:sound");
}

/// Opens Windows' notification settings, where BACKCORD's are turned on;
/// elsewhere there's none to open.
pub fn open_notification_settings() {
    open_system_settings("ms-settings:notifications");
}

fn open_system_settings(page: &'static str) {
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        tracing::info!("not opening the system's settings from the test display");
        return;
    }
    #[cfg(windows)]
    backcord_core::system_program::open_link(page);
    #[cfg(not(windows))]
    tracing::debug!(page, "only Windows has these settings");
}

/// Opens one of BACKCORD's own folders in the file manager, making it first
/// if it isn't there yet, and logs why if it couldn't.
pub fn open_folder(folder: &std::path::Path) {
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        tracing::info!("not opening a folder from the test display");
        return;
    }
    if let Err(error) = std::fs::create_dir_all(folder) {
        return tracing::warn!(%error, "could not make a folder to open");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    let opened = xdg_open(folder.as_os_str());
    // Explorer exits with 1 even when it opened the folder, so only its start counts.
    #[cfg(windows)]
    let opened = std::process::Command::new(backcord_core::system_program::explorer())
        .arg(folder)
        .spawn()
        .map(drop);
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("open")
        .arg(folder)
        .spawn()
        .map(reap);
    if let Err(error) = opened {
        tracing::warn!(%error, "could not open a folder");
    }
}

/// Lets a program started go on by itself. Elsewhere than on Windows a
/// thread waits for it, or it would stay a zombie once it ended.
fn reap(child: std::process::Child) {
    #[cfg(windows)]
    drop(child);
    #[cfg(not(windows))]
    {
        let mut child = child;
        let waiting = std::thread::Builder::new()
            .name("opened-program".into())
            .spawn(move || child.wait());
        if let Err(error) = waiting {
            tracing::warn!(%error, "could not wait for a program opened");
        }
    }
}

/// Starts `xdg-open` without `LD_LIBRARY_PATH`: the libraries BACKCORD was
/// started to find, as from its development shell or a Nix wrapper, are
/// other versions than the browser's, and Firefox exits at once on them.
/// A thread waits for `xdg-open`, so a failure shows in the log.
#[cfg(all(unix, not(target_os = "macos")))]
fn xdg_open(page: &std::ffi::OsStr) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("xdg-open")
        .arg(page)
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::Builder::new()
        .name("xdg-open".into())
        .spawn(move || match child.wait() {
            Ok(status) if !status.success() => {
                tracing::warn!(%status, "the browser did not open a page");
            }
            Err(error) => tracing::warn!(%error, "could not wait for the browser"),
            Ok(_) => {}
        })?;
    Ok(())
}
