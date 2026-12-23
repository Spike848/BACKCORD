//! Video Download: a link's video saved into Downloads by yt-dlp, found
//! beside BACKCORD or on the PATH. BACKCORD doesn't ship it.

use std::path::PathBuf;

/// Where yt-dlp is: beside BACKCORD's own program, else in the PATH's first
/// folder with it. Never by its bare name: Windows would look for that in
/// the folder BACKCORD was started from too, where a download may be.
fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.join(name)))
        .filter(|beside| beside.is_file())
        .or_else(|| on_path(name, &std::env::var_os("PATH")?))
}

/// `name` in the first of the PATH's folders with it; one that isn't whole
/// depends on where BACKCORD was started, so it's passed over.
fn on_path(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
}

/// What to say without yt-dlp.
const MISSING: &str = "yt-dlp isn't installed: put yt-dlp.exe beside BACKCORD.exe";

/// Why a video isn't downloaded, if so: with a proxy or tunnel on, yt-dlp
/// and the ffmpeg it starts would go around it, and show the site and the
/// network this computer's address.
fn around_proxy(proxied: bool) -> Result<(), String> {
    if proxied {
        return Err("yt-dlp would go around BACKCORD's proxy or tunnel".to_owned());
    }
    Ok(())
}

/// The longest a download goes on: a live stream's would never end.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(2 * 60 * 60);

/// Saves the video at `url` into Downloads: the file's name, or why not.
/// yt-dlp ends with BACKCORD, or after [`LONGEST`]. None while a proxy or
/// tunnel is on.
pub async fn download(url: String) -> Result<String, String> {
    around_proxy(crate::discord::proxied())?;
    let folder = crate::chat_export::downloads().ok_or("there's no Downloads folder")?;
    let mut command = tokio::process::Command::new(program().ok_or(MISSING)?);
    command
        .arg("--no-playlist")
        .arg("--restrict-filenames")
        .arg("-P")
        .arg(&folder)
        .arg("-o")
        .arg("%(title).120s [%(id)s].%(ext)s")
        .arg("--print")
        .arg("after_move:filename")
        .arg("--")
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(LONGEST, command.output())
        .await
        .map_err(|_| "it took too long".to_owned())?;
    let output = output.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MISSING.to_owned()
        } else {
            error.to_string()
        }
    })?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let last = said
            .lines()
            .rev()
            .find(|line| line.contains("ERROR"))
            .unwrap_or("yt-dlp couldn't download it");
        return Err(last.trim().chars().take(200).collect());
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    let path = printed
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let path = path.trim();
    let name = std::path::Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let saved = folder.join(&name);
    if saved.is_file() {
        crate::saved_files::mark(&saved);
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_never_goes_around_the_proxy() {
        assert!(around_proxy(false).is_ok());
        assert!(around_proxy(true).is_err_and(|why| why.contains("proxy or tunnel")));
    }

    #[test]
    fn yt_dlp_is_only_taken_from_whole_folders_of_the_path() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("yt-dlp"), "").expect("written");
        let path = std::env::join_paths([
            PathBuf::from("."),
            PathBuf::from("bin"),
            folder.path().to_owned(),
        ])
        .expect("a PATH");
        assert_eq!(on_path("yt-dlp", &path), Some(folder.path().join("yt-dlp")));
        assert_eq!(on_path("missing", &path), None);
        assert_eq!(on_path("yt-dlp", std::ffi::OsStr::new(".")), None);
    }
}
