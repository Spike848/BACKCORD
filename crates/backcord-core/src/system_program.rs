//! Windows' own programs by their whole path, and links handed to Windows
//! without a program between. Started by a bare name, Windows looks beside
//! BACKCORD's own program first: for the portable one, that's often the
//! Downloads folder, where a `reg.exe` or `explorer.exe` left by a page
//! would run instead. Anything BACKCORD starts from Windows goes through
//! here (a test below keeps it so).

use std::path::PathBuf;

/// Windows' folder, as Windows says it, never the environment, which
/// another program can set.
#[cfg(windows)]
fn windows_folder() -> PathBuf {
    folder(windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// The folder a call such as `GetSystemDirectoryW` writes.
#[cfg(windows)]
fn folder(ask: unsafe extern "system" fn(*mut u16, u32) -> u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buffer = [0u16; 1024];
    // SAFETY: the buffer is writable for the length given.
    let length = unsafe { ask(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    // Nothing on an error; the length it wants when the buffer is short.
    let name = buffer.get(..length).filter(|name| !name.is_empty())?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(name)))
}

/// One of the programs in Windows' System32, such as `reg.exe`. Elsewhere
/// the name as it is: only Windows' code asks.
pub fn system(program: &str) -> PathBuf {
    #[cfg(windows)]
    {
        folder(windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW)
            .unwrap_or_else(|| windows_folder().join("System32"))
            .join(program)
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(program)
    }
}

/// Windows' Explorer.
#[cfg(windows)]
pub fn explorer() -> PathBuf {
    windows_folder().join("explorer.exe")
}

/// Windows PowerShell.
pub fn powershell() -> PathBuf {
    system(r"WindowsPowerShell\v1.0\powershell.exe")
}

/// The 32-bit Windows PowerShell, whose speech sees the 32-bit voices too;
/// the usual one where there's none.
#[cfg(windows)]
pub fn powershell_32() -> PathBuf {
    let path = windows_folder().join(r"SysWOW64\WindowsPowerShell\v1.0\powershell.exe");
    if path.is_file() { path } else { powershell() }
}

/// Hands a link such as `mailto:` or `ms-settings:` to what Windows opens
/// it with, from a thread of its own, and logs why if it couldn't. Only a
/// link goes: a path, or a `file:` one, never does.
#[cfg(windows)]
pub fn open_link(link: &str) {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    if !is_link(link) {
        tracing::warn!("not handing Windows what isn't a link");
        return;
    }
    let file: Vec<u16> = link.encode_utf16().chain([0]).collect();
    let spawned = std::thread::Builder::new()
        .name("backcord-open-link".into())
        .spawn(move || {
            // The shell's handlers may need COM.
            // SAFETY: COM for this thread, let go of below as it ends.
            let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            // SAFETY: the link ends with a zero and outlives the call; the
            // rest may be null.
            let answer = unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    file.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                )
            };
            // Above 32 it went; up to it, it's an error's number.
            if answer as isize <= 32 {
                tracing::warn!(error = answer as isize, "could not open a link");
            }
            if ready {
                // SAFETY: as many times as it was readied.
                unsafe { CoUninitialize() };
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not open a link");
    }
}

/// Whether `link` is `scheme:rest`, with a scheme longer than a drive's
/// letter that isn't `file`, and nothing a C string would end at.
#[cfg(any(windows, test))]
fn is_link(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            && !scheme.eq_ignore_ascii_case("file")
    }) && !link.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_go_to_windows() {
        for link in ["mailto:a@example.com", "ms-settings:sound", "steam://run"] {
            assert!(is_link(link), "{link}");
        }
        for path in [
            r"C:\x.exe",
            r"\\host\share\x.exe",
            "file:///C:/x.exe",
            "FILE:x",
            "calc.exe",
            r".\a:b",
            ":x",
            "steam://a\0b",
        ] {
            assert!(!is_link(path), "{path:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_programs_are_whole_paths_that_exist() {
        for path in [
            system("reg.exe"),
            system("cmd.exe"),
            system("taskkill.exe"),
            system("tracert.exe"),
            system("ping.exe"),
            explorer(),
            powershell(),
            powershell_32(),
        ] {
            assert!(path.is_absolute() && path.is_file(), "{}", path.display());
        }
    }

    /// No source starts one of Windows' programs by its bare name.
    #[test]
    fn no_windows_program_starts_by_a_bare_name() {
        const NAMES: [&str; 14] = [
            "cmd",
            "cscript",
            "explorer",
            "msiexec",
            "netsh",
            "ping",
            "powershell",
            "reg",
            "regsvr32",
            "rundll32",
            "schtasks",
            "taskkill",
            "tracert",
            "wscript",
        ];
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the crates' folder");
        let mut folders: Vec<PathBuf> = ["core", "discord", "iced", "iced-kit"]
            .iter()
            .map(|name| crates.join(format!("backcord-{name}")).join("src"))
            .collect();
        folders.push(crates.parent().expect("the repository").join("src"));
        let mut read = 0;
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for path in entries.flatten().map(|entry| entry.path()) {
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if path.extension().is_none_or(|extension| extension != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("a source");
                read += 1;
                for started in text.split("Command::new(\"").skip(1) {
                    let name = started.split('"').next().unwrap_or_default();
                    let name = name.strip_suffix(".exe").unwrap_or(name);
                    assert!(
                        !NAMES.contains(&name),
                        "{} starts {name} by its bare name: use system_program",
                        path.display()
                    );
                }
            }
        }
        assert!(read > 100, "only {read} sources found");
    }
}
