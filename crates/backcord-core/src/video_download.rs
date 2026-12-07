//! Video Download: a link's video saved into Downloads by yt-dlp, found
//! beside BACKCORD or on the PATH. BACKCORD doesn't ship it.

use std::path::PathBuf;

/// Where yt-dlp is: beside BACKCORD's own program, else by name on the PATH.
fn program() -> PathBuf {
    let name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.join(name)))
        .filter(|beside| beside.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Saves the video at `url` into Downloads: the file's name, or why not.
pub async fn download(url: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || run(&url))
        .await
        .map_err(|error| error.to_string())?
}

fn run(url: &str) -> Result<String, String> {
    let folder = crate::chat_export::downloads().ok_or("there's no Downloads folder")?;
    let mut command = std::process::Command::new(program());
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
        .arg(url);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let output = command.output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "yt-dlp isn't installed: put yt-dlp.exe beside BACKCORD.exe".to_owned()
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
    Ok(std::path::Path::new(path.trim()).file_name().map_or_else(
        || path.trim().to_owned(),
        |name| name.to_string_lossy().into_owned(),
    ))
}
