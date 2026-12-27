//! What BACKCORD does with a file somebody else named or sent as it goes to
//! disk: the name it's given, and Windows' mark that it came from the
//! internet, so that Windows warns before it runs and Office opens it in
//! Protected View. Everything that saves such a file goes through here.

use std::path::Path;

/// The longest name [`safe_name`] gives, in bytes: file systems stop at 255,
/// and a download's own name while it comes is longer.
const LONGEST: usize = 200;

/// The longest ending kept whole when a long name is cut.
const LONGEST_ENDING: usize = 20;

/// `name` as a file's or a folder's on every system: without control and
/// hidden characters, which can turn round how its ending reads, with `_`
/// for what a path can't hold, no dots or spaces at its ends, not one of
/// the names Windows keeps for devices, and not too long. `fallback` when
/// nothing of it is left.
pub fn safe_name(name: &str, fallback: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|&c| !crate::security::hidden_in_name(c))
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let ends = |c: char| c == '.' || c.is_whitespace();
    let clean = shorter(clean.trim_matches(ends));
    let clean = clean.trim_end_matches(ends);
    if clean.is_empty() {
        fallback.to_owned()
    } else if device(clean) {
        format!("_{clean}")
    } else {
        clean.to_owned()
    }
}

/// `name` cut to [`LONGEST`] bytes, its ending kept.
fn shorter(name: &str) -> String {
    if name.len() <= LONGEST {
        return name.to_owned();
    }
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if name.len() - dot <= LONGEST_ENDING => name.split_at(dot),
        _ => (name, ""),
    };
    let mut end = (LONGEST - ending.len()).min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ending}", &stem[..end])
}

/// Whether Windows takes `name` for a device's, as `CON` or `com1.txt`.
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(number) = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut number = number.chars();
    // Windows reads the raised 1, 2 and 3 as the digits.
    matches!(number.next(), Some('0'..='9' | '¹' | '²' | '³')) && number.next().is_none()
}

/// Marks the file at `path` as from the internet, as browsers do. The mark
/// says nothing of where from: an attachment's address is signed. A disk
/// that holds no marks, such as a FAT one, leaves the file without.
#[cfg(windows)]
pub fn mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Err(error) = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        tracing::debug!(%error, "could not mark a saved file as from the internet");
    }
}

/// Marks the file at `path` as from the internet, where the system has such
/// a mark: only Windows does.
#[cfg(not(windows))]
pub fn mark(_path: &Path) {}

/// Whether the file at `path` has that mark, from BACKCORD or a browser.
#[cfg(windows)]
pub fn is_marked(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::read(stream).is_ok_and(|mark| {
        // Zone 3 is the internet, 4 what Windows holds unsafe.
        String::from_utf8_lossy(&mark)
            .lines()
            .filter_map(|line| line.trim().strip_prefix("ZoneId="))
            .any(|zone| matches!(zone.trim(), "3" | "4"))
    })
}

/// Whether the file at `path` has that mark: only Windows has one.
#[cfg(not(windows))]
pub fn is_marked(_path: &Path) -> bool {
    false
}

/// Writes somebody else's file at `path`, marked as from the internet.
pub fn write(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    std::fs::write(path, data)?;
    mark(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strangers_name_becomes_one_every_system_takes() {
        for (name, safe) in [
            ("cat.png", "cat.png"),
            ("général 1.txt", "général 1.txt"),
            ("a/b\\c:d.png", "a_b_c_d.png"),
            ("..\\..\\evil.exe", "_.._evil.exe"),
            ("notes.txt:hidden", "notes.txt_hidden"),
            ("cat\u{202e}gnp.exe", "catgnp.exe"),
            ("setup.exe. . ", "setup.exe"),
            (".hidden", "hidden"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1 .log", "_com1 .log"),
            ("LPT³", "_LPT³"),
            ("com10.txt", "com10.txt"),
            ("console.log", "console.log"),
            ("...", "file"),
            ("", "file"),
        ] {
            assert_eq!(safe_name(name, "file"), safe, "{name:?}");
        }
    }

    #[test]
    fn a_long_name_is_cut_and_keeps_its_ending() {
        let cut = safe_name(&format!("{}.png", "é".repeat(300)), "file");
        assert!(cut.len() <= LONGEST, "{}", cut.len());
        assert!(cut.ends_with("é.png"));
        assert!(safe_name(&"a".repeat(900), "file").len() <= LONGEST);
    }

    #[test]
    fn a_written_file_keeps_its_bytes_and_on_windows_its_mark() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.txt");
        write(&path, b"hello").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        // The mark is no file of its own.
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        let own = folder.path().join("own.txt");
        std::fs::write(&own, b"made here").unwrap();
        assert!(!is_marked(&own));
        std::fs::remove_file(own).unwrap();
        #[cfg(windows)]
        {
            let mut stream = path.clone().into_os_string();
            stream.push(":Zone.Identifier");
            if let Ok(mark) = std::fs::read_to_string(stream) {
                assert_eq!(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
                assert!(is_marked(&path));
            }
        }
    }
}
