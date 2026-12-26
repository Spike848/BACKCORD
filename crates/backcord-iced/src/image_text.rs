//! Image Text (OCR)'s reading of a picture's text, by what this system
//! has: Windows' own reader (Windows.Media.Ocr, through Windows
//! PowerShell, which every Windows 10 and 11 has), or the `tesseract`
//! program elsewhere. The picture is a file on this PC; nothing leaves it.

use std::{
    path::Path,
    process::{Command, Stdio},
};

/// The script that asks Windows' reader, written beside the picture.
#[cfg(windows)]
const SCRIPT: &str = include_str!("image_text.ps1");

/// What kind of picture `bytes` are, by how they start, as a file's
/// extension; none for what the readers don't take.
pub fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'B', b'M', ..] => Some("bmp"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

/// A reader's text without what it adds: spaces at the lines' ends, empty
/// lines around it, the page's end.
pub fn tidy(text: &str) -> String {
    text.replace(['\u{c}', '\u{feff}'], "")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Runs a reader: its text, or `failed`; `missing` when it isn't there.
fn run(command: &mut Command, missing: &str, failed: &str) -> Result<String, String> {
    let output = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| missing.to_owned())?;
    if !output.status.success() {
        tracing::debug!(
            error = %String::from_utf8_lossy(&output.stderr),
            "the text reader failed"
        );
        return Err(failed.to_owned());
    }
    Ok(tidy(&String::from_utf8_lossy(&output.stdout)))
}

/// The text of the picture in the file `image`, read in `language` (a
/// Windows language tag such as `en-US`, or empty for the person's own).
/// It waits for the reader: call it off the window's thread.
#[cfg(windows)]
pub fn read(image: &Path, language: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    /// No console window flashes.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = image.with_extension("ps1");
    std::fs::write(&script, SCRIPT)
        .map_err(|_| "Could not write to the temporary folder.".to_owned())?;
    let mut command = Command::new(backcord_core::system_program::powershell());
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg("-Path")
        .arg(image);
    if !language.is_empty() {
        command.args(["-Lang", language]);
    }
    command.creation_flags(CREATE_NO_WINDOW);
    let text = run(
        &mut command,
        "Windows PowerShell wasn't found to read the text.",
        "Windows couldn't read the text of this image.",
    );
    std::fs::remove_file(&script).ok();
    text
}

/// The text of the picture in the file `image`, read in `language`
/// (tesseract's, such as `eng` or `ita+eng`, or empty for its own).
/// It waits for the reader: call it off the window's thread.
#[cfg(not(windows))]
pub fn read(image: &Path, language: &str) -> Result<String, String> {
    let mut command = Command::new("tesseract");
    command.arg(image).arg("stdout");
    if !language.is_empty() {
        command.args(["-l", language]);
    }
    run(
        &mut command,
        "Tesseract isn't installed: install it to read the text of images.",
        "Tesseract couldn't read the text of this image.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_told_by_how_they_start() {
        assert_eq!(extension(b"\x89PNG\r\n\x1a\n..."), Some("png"));
        assert_eq!(extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(extension(b"GIF89a"), Some("gif"));
        assert_eq!(extension(b"RIFF\x10\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(extension(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(extension(b"<html>"), None);
    }

    #[test]
    fn a_readers_text_is_tidied() {
        assert_eq!(
            tidy("\u{feff}Hello  \r\n  second line \n\n\u{c}"),
            "Hello\n  second line"
        );
        assert_eq!(tidy(" \n\u{c}"), "");
    }
}
