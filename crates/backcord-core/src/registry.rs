//! What BACKCORD reads in Windows' registry about other programs, asked of
//! Windows itself: no `reg.exe` starts for it.

use std::path::PathBuf;

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_WOW64_32KEY,
            RRF_RT_REG_SZ, RegCloseKey, RegGetValueW, RegOpenKeyExW,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The program the registry's App Paths name for `exe`, the machine's or
/// else the user's, where it's still there.
pub fn app_path(exe: &str) -> Option<PathBuf> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .filter_map(|root| default_text(root, &key))
        .map(|path| PathBuf::from(path.trim().trim_matches('"')))
        .find(|path| path.is_file())
}

/// Whether the machine's 32-bit programs have this key.
pub fn machine_has_32(key: &str) -> bool {
    let mut opened = HKEY::default();
    // SAFETY: the key's name ends with a zero and outlives the call, and
    // what it opens is closed once.
    unsafe {
        let found = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            None,
            KEY_QUERY_VALUE | KEY_WOW64_32KEY,
            &mut opened,
        ) == ERROR_SUCCESS;
        if found {
            let _ = RegCloseKey(opened);
        }
        found
    }
}

/// A key's own value, where it's plain text.
fn default_text(root: HKEY, key: &str) -> Option<String> {
    // The longest path Windows takes, and its zero.
    let mut value = vec![0u16; 32_768];
    let mut size = u32::try_from(size_of_val(value.as_slice())).ok()?;
    // SAFETY: the key's name ends with a zero; at most `size` bytes are
    // written to `value`, and a longer value is an error.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let text = value.split(|unit| *unit == 0).next()?;
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_windows_always_has_and_nothing_else() {
        assert!(machine_has_32(r"SOFTWARE\Microsoft\Windows\CurrentVersion"));
        assert!(!machine_has_32(r"SOFTWARE\BACKCORD no such key"));
        assert_eq!(app_path("backcord-no-such-program.exe"), None);
        let kind = default_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\.txt");
        assert!(kind.is_some_and(|kind| kind.starts_with("txtfile")));
    }

    /// The same answer `reg.exe` gives for the voice Voice Narrator asks for.
    #[test]
    fn the_32_bit_keys_are_those_reg_exe_finds() {
        const VOICE: &str = r"SOFTWARE\Microsoft\Speech\Voices\Tokens\LQRoberto";
        let shown = std::process::Command::new(crate::system_program::system("reg.exe"))
            .args(["query", &format!(r"HKLM\{VOICE}"), "/reg:32"])
            .output()
            .expect("reg.exe runs");
        assert_eq!(machine_has_32(VOICE), shown.status.success());
    }

    /// The same program `reg.exe` names, for the browsers this PC has.
    #[test]
    fn app_paths_are_those_reg_exe_shows() {
        'programs: for exe in ["chrome.exe", "firefox.exe", "msedge.exe", "brave.exe"] {
            let mut shown = None;
            for root in ["HKLM", "HKCU"] {
                let key =
                    format!(r"{root}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
                let output = std::process::Command::new(crate::system_program::system("reg.exe"))
                    .args(["query", &key, "/ve"])
                    .output()
                    .expect("reg.exe runs");
                let said = String::from_utf8_lossy(&output.stdout);
                // A path with variables in it, which reg.exe leaves as they
                // are, or with letters of the console's code page, as a
                // person's name has, can't be compared.
                if said.contains("REG_EXPAND_SZ") {
                    continue 'programs;
                }
                let Some((_, path)) = said.lines().find_map(|line| line.split_once("REG_SZ"))
                else {
                    continue;
                };
                if path.contains(char::REPLACEMENT_CHARACTER) {
                    continue 'programs;
                }
                let path = PathBuf::from(path.trim().trim_matches('"'));
                if path.is_file() {
                    shown = Some(path);
                    break;
                }
            }
            assert_eq!(app_path(exe), shown, "{exe}");
        }
    }
}
