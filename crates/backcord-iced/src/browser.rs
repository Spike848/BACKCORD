//! Opens web pages in the browser people chose (so far only Discord's
//! captcha while linking), and BACKCORD's folders in the file manager. On the private test display, and in tests, no
//! page opens: the host's browser would show it.

/// Opens `page` in the default browser, and logs why if it couldn't.
pub fn open(page: &str) {
    // Only web pages: anything else (a file, a program, another scheme)
    // Windows would hand to whatever opens it.
    if !backcord_core::links::openable(page) {
        tracing::warn!("refused to open something that isn't a web page");
        return;
    }
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        tracing::info!(page, "not opening a page from the test display");
        return;
    }
    // Open in App: Spotify's and Steam's pages in their apps, on Windows.
    #[cfg(windows)]
    if backcord_core::extras::open_in_app()
        && let Some(uri) = backcord_core::links::app_uri(page)
        && std::process::Command::new("explorer.exe")
            .arg(&uri)
            .spawn()
            .is_ok()
    {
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
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        tracing::info!("not opening sound settings from the test display");
    } else if cfg!(windows)
        && let Err(error) = std::process::Command::new("explorer.exe")
            .arg("ms-settings:sound")
            .spawn()
    {
        tracing::warn!(%error, "could not open Windows' sound settings");
    }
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
    let opened = std::process::Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map(drop);
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("open")
        .arg(folder)
        .spawn()
        .map(drop);
    if let Err(error) = opened {
        tracing::warn!(%error, "could not open a folder");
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
