//! Starting BACKCORD when the person signs in to their computer: a value in the
//! registry's Run key on Windows, an XDG autostart entry on Linux. The entry is
//! the setting, so one turned off in Task Manager, or a deleted file, shows as
//! off in Settings too. It starts BACKCORD with `--background`, in the tray.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Whether this platform can start BACKCORD at sign-in.
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", windows));

/// The name the entry goes by: the Run key's value, and the Inno Setup
/// installer's, which writes the same one.
#[cfg(windows)]
const NAME: &str = "BACKCORD";

/// Whether BACKCORD starts when the person signs in.
pub fn enabled() -> bool {
    platform::enabled()
}

/// The data folder this BACKCORD runs on, as `launch` chose it, which
/// [`runs_on`] keeps for Settings' switch to name.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Starts BACKCORD at sign-in, or stops it.
pub fn set(on: bool) -> std::io::Result<()> {
    match on {
        true => {
            let root = FOLDER
                .get()
                .ok_or_else(|| std::io::Error::other("BACKCORD's data folder isn't known yet"))?;
            platform::write(&command(root)?)
        }
        false => platform::remove(),
    }
}

/// Keeps `root`, the data folder this BACKCORD runs on, for [`set`].
pub fn runs_on(root: &Path) {
    let _ = FOLDER.set(root.to_owned());
}

/// Points an entry at this BACKCORD on the folder [`runs_on`] kept, after
/// its folder moved or an update.
pub fn refresh() {
    if enabled()
        && let Err(error) = set(true)
    {
        tracing::warn!(%error, "could not update starting at sign-in");
    }
}

/// Points an entry at `program`, which an update put in this one's place as
/// it quits: nothing starts to [`refresh`] it before the next sign-in, which
/// found the old name gone.
pub fn follow(program: &Path) {
    // An account's own window leaves it naming the main BACKCORD.
    let own = std::env::var_os("BACKCORD_WINDOW_ACCOUNT").is_some_and(|id| !id.is_empty());
    let Some(root) = FOLDER.get().filter(|_| !own && enabled()) else {
        return;
    };
    let written = path_text(program.to_owned()).and_then(|program| {
        let mut command = vec![program, "--background".to_owned()];
        command.extend(on_folder(root)?);
        platform::write(&command)
    });
    if let Err(error) = written {
        tracing::warn!(%error, "could not update starting at sign-in");
    }
}

/// What starts BACKCORD in the tray, with `root`, the data folder this one
/// uses, when it isn't the usual one. It used to search the raw command line
/// for `--data-dir`, which also found one smuggled in after `--open-link`
/// by a link (`discord://…" --data-dir "\\host\share`): the Run key then
/// started every later sign-in on that folder.
fn command(root: &Path) -> std::io::Result<Vec<String>> {
    let program = backcord_core::program_path()?;
    #[cfg(target_os = "linux")]
    let program = wrapper(crate::desktop_entry::appimage(&program).unwrap_or(program));
    let mut command = vec![path_text(program)?, "--background".to_owned()];
    command.extend(on_folder(root)?);
    Ok(command)
}

/// The wrapper beside a program Nix wrapped (`.BACKCORD-wrapped`), or the
/// program itself. The wrapper names the libraries BACKCORD loads as it runs:
/// started without it at sign-in, BACKCORD found none of them.
#[cfg(any(target_os = "linux", test))]
fn wrapper(program: PathBuf) -> PathBuf {
    let beside = program
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('.')?.strip_suffix("-wrapped"))
        .map(|name| program.with_file_name(name))
        .filter(|beside| beside.is_file());
    beside.unwrap_or(program)
}

/// What a start is given to run on `root`: nothing for the usual folder.
fn on_folder(root: &Path) -> std::io::Result<Vec<String>> {
    let usual = backcord_core::default_directory().ok();
    if usual.as_deref() == Some(root) {
        return Ok(Vec::new());
    }
    Ok(vec![
        "--data-dir".to_owned(),
        path_text(std::path::absolute(root)?)?,
    ])
}

/// What a start is given to run on the folder [`runs_on`] kept, for the
/// taskbar's menu.
#[cfg(windows)]
pub(crate) fn folder_arguments() -> std::io::Result<Vec<String>> {
    FOLDER.get().map_or(Ok(Vec::new()), |root| on_folder(root))
}

pub(crate) fn path_text(path: PathBuf) -> std::io::Result<String> {
    path.into_os_string()
        .into_string()
        .map_err(|path| std::io::Error::other(format!("{} isn't valid Unicode", path.display())))
}

/// One argument of the command line, quoted when it holds a space, as
/// Windows splits a command line into arguments.
#[cfg(any(windows, test))]
pub(crate) fn windows_argument(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    windows_quoted(argument)
}

/// The program a command line runs, always quoted as Windows registers one:
/// a protocol handler's, and the `Run` key's, name it that way whatever the
/// path holds, so a path that later gains a space still runs that program
/// rather than a longer name of its own.
#[cfg(any(windows, test))]
pub(crate) fn windows_program(program: &str) -> String {
    windows_quoted(program)
}

/// `argument` quoted and escaped as Windows splits a command line.
#[cfg(any(windows, test))]
fn windows_quoted(argument: &str) -> String {
    // Backslashes count only before a quote, where each is doubled.
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(character);
                backslashes = 0;
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(not(any(target_os = "linux", windows)))]
use none as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use crate::desktop_entry;

    pub fn enabled() -> bool {
        config().is_some_and(|config| entry_enabled(&config))
    }

    pub fn write(command: &[String]) -> std::io::Result<()> {
        let config = config().ok_or_else(|| std::io::Error::other("no home folder"))?;
        write_entry(&config, command)
    }

    pub fn remove() -> std::io::Result<()> {
        match config() {
            Some(config) => match std::fs::remove_file(entry(&config)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                result => result,
            },
            None => Ok(()),
        }
    }

    /// `$XDG_CONFIG_HOME`, or `~/.config`.
    fn config() -> Option<PathBuf> {
        desktop_entry::xdg_home("XDG_CONFIG_HOME", ".config")
    }

    fn entry(config: &Path) -> PathBuf {
        config
            .join("autostart")
            .join(format!("{}.desktop", crate::icon::APP_ID))
    }

    /// The entry is there and not turned off, as desktops turn one off
    /// without deleting it.
    pub(super) fn entry_enabled(config: &Path) -> bool {
        std::fs::read_to_string(entry(config)).is_ok_and(|entry| {
            !entry.lines().any(|line| {
                matches!(
                    line.replace(' ', "").as_str(),
                    "Hidden=true" | "X-GNOME-Autostart-enabled=false"
                )
            })
        })
    }

    pub(super) fn write_entry(config: &Path, command: &[String]) -> std::io::Result<()> {
        let exec: Vec<String> = command
            .iter()
            .map(|argument| desktop_entry::quoted(argument))
            .collect();
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=BACKCORD\n\
             Comment=Starts BACKCORD in the system tray when you sign in\n\
             Exec={}\nIcon={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exec.join(" "),
            crate::icon::APP_ID,
        );
        desktop_entry::write(&entry(config), text.as_bytes())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn writes_an_entry_that_starts_in_the_tray() {
            let config = tempfile::tempdir().unwrap();
            assert!(!entry_enabled(config.path()));
            let command = [
                "/opt/BACKCORD Builds/backcord".to_owned(),
                "--background".to_owned(),
                "--data-dir".to_owned(),
                "/home/a/100% $data".to_owned(),
            ];
            write_entry(config.path(), &command).unwrap();
            assert!(entry_enabled(config.path()));
            let text = std::fs::read_to_string(entry(config.path())).unwrap();
            assert!(text.contains(
                r#"Exec="/opt/BACKCORD Builds/backcord" --background --data-dir "/home/a/100%% \\$data""#
            ));
            assert!(text.contains("Name=BACKCORD\n"));
        }

        #[test]
        fn an_entry_a_desktop_turned_off_is_off() {
            let config = tempfile::tempdir().unwrap();
            write_entry(config.path(), &["backcord".to_owned()]).unwrap();
            let path = entry(config.path());
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::write(&path, text.replace("enabled=true", "enabled=false")).unwrap();
            assert!(!entry_enabled(config.path()));
            std::fs::write(&path, "[Desktop Entry]\nHidden=true\n").unwrap();
            assert!(!entry_enabled(config.path()));
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::io;

    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager's Startup apps page keeps an entry turned off.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn enabled() -> bool {
        let run = query(RUN, RRF_RT_REG_SZ);
        // Its first byte is odd while Task Manager has the entry turned off.
        let off = query(APPROVED, RRF_RT_REG_BINARY)
            .is_some_and(|approved| approved.first().is_some_and(|byte| byte & 1 == 1));
        run.is_some() && !off
    }

    pub fn write(command: &[String]) -> io::Result<()> {
        let line: Vec<String> = command
            .iter()
            .enumerate()
            .map(|(at, argument)| match at {
                0 => super::windows_program(argument),
                _ => super::windows_argument(argument),
            })
            .collect();
        let value = wide(&line.join(" "));
        // SAFETY: the key, name and value are NUL-terminated UTF-16 that live
        // through the call, and the size given is the value's in bytes.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                wide(super::NAME).as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        checked(status)?;
        // Turning it on here turns it on in Task Manager too.
        delete(APPROVED)
    }

    pub fn remove() -> io::Result<()> {
        delete(RUN)?;
        delete(APPROVED)
    }

    fn delete(key: &str) -> io::Result<()> {
        // SAFETY: the key and name are NUL-terminated UTF-16 that live
        // through the call.
        let status = unsafe {
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(super::NAME).as_ptr(),
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => Ok(()),
            status => checked(status),
        }
    }

    /// The entry's value under `key`, if it has one of the `kind` asked for.
    fn query(key: &str, kind: u32) -> Option<Vec<u8>> {
        let (key, name) = (wide(key), wide(super::NAME));
        let mut size = 0u32;
        // SAFETY: the key and name are NUL-terminated UTF-16 that live
        // through the call; with no buffer it only writes the size.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: as above, and `data` holds the `size` bytes it may write.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        (status == ERROR_SUCCESS).then(|| {
            data.truncate(size as usize);
            data
        })
    }

    fn checked(status: WIN32_ERROR) -> io::Result<()> {
        match status {
            ERROR_SUCCESS => Ok(()),
            status => Err(io::Error::from_raw_os_error(status as i32)),
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Writes the current user's registry: run it under Wine with a
    /// throwaway WINEPREFIX, not on a Windows account.
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        #[ignore = "writes the current user's Run key"]
        fn turns_on_and_off_as_task_manager_sees_it() {
            assert!(crate::autostart::under_wine(), "not on a Windows account");
            remove().unwrap();
            assert!(!enabled());
            write(&[
                r"C:\Program Files\BACKCORD\backcord.exe".into(),
                "--background".into(),
            ])
            .unwrap();
            assert!(enabled());
            let value = query(RUN, RRF_RT_REG_SZ).unwrap();
            let text: Vec<u16> = value
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|&unit| unit != 0)
                .collect();
            assert_eq!(
                String::from_utf16(&text).unwrap(),
                r#""C:\Program Files\BACKCORD\backcord.exe" --background"#
            );
            // Task Manager turns it off with an odd first byte.
            let disabled = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: the key and name are NUL-terminated UTF-16 that live
            // through the call, and the size given is `disabled`'s.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    wide(APPROVED).as_ptr(),
                    wide(super::super::NAME).as_ptr(),
                    windows_sys::Win32::System::Registry::REG_BINARY,
                    disabled.as_ptr().cast(),
                    disabled.len() as u32,
                )
            };
            checked(status).unwrap();
            assert!(!enabled());
            write(&["backcord.exe".into()]).unwrap();
            assert!(enabled(), "turning it on here turns it on in Task Manager");
            remove().unwrap();
            assert!(!enabled());
            assert!(query(APPROVED, RRF_RT_REG_BINARY).is_none());
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod none {
    pub fn enabled() -> bool {
        false
    }

    pub fn write(_: &[String]) -> std::io::Result<()> {
        Err(std::io::Error::other(
            "starting at sign-in isn't supported here",
        ))
    }

    pub fn remove() -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether Wine runs this, for the tests that write the current user's
/// registry: on Windows they'd undo what the person set.
#[cfg(all(test, windows))]
pub(crate) fn under_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let library: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    // SAFETY: both names end with a zero and outlive the calls, and ntdll is
    // in every process from its start to its end.
    unsafe {
        let library = GetModuleHandleW(library.as_ptr());
        GetProcAddress(library, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{command, windows_argument, windows_program, wrapper};

    #[test]
    fn a_program_nix_wrapped_starts_through_its_wrapper() {
        let folder = tempfile::tempdir().unwrap();
        let wrapped = folder.path().join(".BACKCORD-wrapped");
        assert_eq!(wrapper(wrapped.clone()), wrapped, "no wrapper there");
        let program = folder.path().join("BACKCORD");
        std::fs::write(&program, "wrapper").unwrap();
        assert_eq!(wrapper(wrapped), program);
        assert_eq!(wrapper(program.clone()), program);
    }

    #[test]
    fn the_command_names_the_folder_it_was_given_and_nothing_else() {
        let folder = std::path::absolute("autostart-test-folder").unwrap();
        let line = command(&folder).unwrap();
        assert_eq!(line[1], "--background");
        assert_eq!(
            line[2..],
            ["--data-dir".to_owned(), folder.to_str().unwrap().to_owned()]
        );
        // The usual folder needs no option.
        if let Ok(usual) = backcord_core::default_directory() {
            assert_eq!(command(&usual).unwrap().len(), 2);
        }
    }

    #[test]
    fn quotes_windows_arguments_as_windows_splits_them() {
        assert_eq!(windows_argument("--background"), "--background");
        assert_eq!(
            windows_argument(r"C:\Users\A B\BACKCORD\backcord.exe"),
            r#""C:\Users\A B\BACKCORD\backcord.exe""#
        );
        assert_eq!(windows_argument(r"C:\A B\"), r#""C:\A B\\""#);
        assert_eq!(windows_argument(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(windows_argument(""), r#""""#);
    }

    #[test]
    fn quotes_a_program_whether_or_not_it_needs_it() {
        assert_eq!(
            windows_program(r"C:\Apps\BACKCORD\backcord.exe"),
            r#""C:\Apps\BACKCORD\backcord.exe""#
        );
        assert_eq!(
            windows_program(r"C:\A B\backcord.exe"),
            r#""C:\A B\backcord.exe""#
        );
    }
}
