//! YouTube videos played in place, as Discord's client plays them in a
//! link's card. YouTube gives no plain address for a video's file, so
//! yt-dlp, a program the person installs (BACKCORD carries no copy), finds
//! the address of one that holds both pictures and sound; it then plays as
//! a message's video does ([`crate::playback`]), downloaded in parts with
//! HTTP Range requests by BACKCORD's own client. Without yt-dlp the video
//! says how to get it, and its page still opens in the browser.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::RwLock,
    time::Duration,
};

/// A YouTube video to play: its id and where to start, in milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YouTube {
    pub id: String,
    pub start_ms: u64,
}

impl YouTube {
    /// The video a link leads to, starting where its `t=` or `start=` says.
    pub fn of(url: &str) -> Option<Self> {
        Some(Self {
            id: video_id(url)?.to_owned(),
            start_ms: start_ms(url).unwrap_or(0),
        })
    }

    /// Its page, as yt-dlp is given it: built from the checked id alone, so
    /// nothing from a message reaches yt-dlp's arguments.
    pub fn page(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.id)
    }
}

/// The format yt-dlp picks: one file with pictures and sound, which the
/// player opens on its own (MP4 first, as YouTube's H.264 and AAC), at most
/// 720 lines tall.
pub const FORMAT: &str = "best[ext=mp4][height<=720]/best[height<=720]/best";

/// What a video says when yt-dlp isn't found.
pub const MISSING: &str = "Playing YouTube videos here needs yt-dlp. Install it, or set where it is in Settings > Extra Features.";
/// What a video says when yt-dlp found no file to play.
pub const FAILED: &str = "yt-dlp couldn't get this video. Open it in the browser.";

/// How long yt-dlp may take to answer.
const TIMEOUT: Duration = Duration::from_secs(60);

/// yt-dlp's file's name.
const NAME: &str = if cfg!(windows) {
    "yt-dlp.exe"
} else {
    "yt-dlp"
};

/// Where Settings says yt-dlp is, if it says.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Sets where yt-dlp is: none to look for it beside BACKCORD and on the
/// PATH.
pub fn set_program(path: Option<PathBuf>) {
    if let Ok(mut chosen) = CHOSEN.write() {
        *chosen = path;
    }
}

/// yt-dlp, where Settings says, else beside BACKCORD, else on the PATH;
/// none when it isn't there.
pub fn program() -> Option<PathBuf> {
    let chosen = CHOSEN.read().ok().and_then(|chosen| chosen.clone());
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    find(
        chosen.as_deref(),
        beside.as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

/// yt-dlp at `chosen` when given (a folder holding it, or the file
/// itself), else in the folder `beside`, else in one of `path`'s.
fn find(chosen: Option<&Path>, beside: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(chosen) = chosen {
        let file = if chosen.is_dir() {
            chosen.join(NAME)
        } else {
            chosen.to_path_buf()
        };
        return file.is_file().then_some(file);
    }
    beside
        .map(|folder| folder.join(NAME))
        .into_iter()
        .chain(path.into_iter().flat_map(|path| {
            std::env::split_paths(path)
                .map(|folder| folder.join(NAME))
                .collect::<Vec<_>>()
        }))
        .find(|file| file.is_file())
}

/// yt-dlp's arguments: the address of the chosen format's file, alone.
pub fn arguments(video: &YouTube) -> Vec<String> {
    [
        "--no-playlist",
        "--no-warnings",
        "--no-config",
        "-f",
        FORMAT,
        "-g",
        "--",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain([video.page()])
    .collect()
}

/// Asks `program` (yt-dlp) for the address of `video`'s file. The error is
/// what the video says.
pub async fn resolve(program: &Path, video: &YouTube) -> Result<String, &'static str> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(arguments(video))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        /// No console window flashes up for it.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = match tokio::time::timeout(TIMEOUT, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            tracing::warn!(%error, program = %program.display(), "could not start yt-dlp");
            return Err(MISSING);
        }
        Err(_) => {
            tracing::warn!("yt-dlp took too long");
            return Err(FAILED);
        }
    };
    let url = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("https://") || line.starts_with("http://"))
        .map(str::to_owned);
    match url {
        Some(url) if output.status.success() => Ok(url),
        _ => {
            let said = String::from_utf8_lossy(&output.stderr);
            tracing::warn!(
                status = %output.status,
                said = said.trim(),
                id = video.id,
                "yt-dlp found no file for a YouTube video"
            );
            Err(FAILED)
        }
    }
}

/// The id of the YouTube video `url` leads to: a watch page's `v=`, a
/// youtu.be link's path, or an embed, Shorts, live or old `/v/` path.
pub fn video_id(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, rest) = rest.split_at(end);
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    let id = match host {
        "youtu.be" => path.trim_start_matches('/').split('/').next(),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            match path.trim_matches('/').split_once('/') {
                Some(("embed" | "shorts" | "live" | "v" | "e", id)) => id.split('/').next(),
                None if path.trim_matches('/') == "watch" => parameter(rest, "v"),
                _ => None,
            }
        }
        _ => None,
    }?;
    (id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
    .then_some(id)
}

/// Where `url` starts its video, in milliseconds: its `t=` or `start=`,
/// in its query or after its `#`, as seconds (`90`, `90s`) or hours,
/// minutes and seconds (`1h2m3s`).
pub fn start_ms(url: &str) -> Option<u64> {
    let rest = url.split_once(['?', '#'])?.1;
    let time = parameter(rest, "t").or_else(|| parameter(rest, "start"))?;
    let mut seconds = 0u64;
    let mut number = String::new();
    for c in time.chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        seconds += number.parse::<u64>().ok()? * unit;
        number.clear();
    }
    if !number.is_empty() {
        seconds += number.parse::<u64>().ok()?;
    }
    (seconds > 0).then_some(seconds * 1000)
}

/// A query's or fragment's `name=` value, from the text after a URL's path.
fn parameter<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    rest.split(['?', '#', '&'])
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dQw4w9WgXcQ";

    #[test]
    fn every_kind_of_youtube_link_gives_its_video() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=5",
            "http://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc&t=42",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ?start=30",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ?feature=shared",
            "https://WWW.YouTube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(video_id(url), Some(ID), "{url}");
        }
    }

    #[test]
    fn other_links_give_no_video() {
        for url in [
            "https://www.youtube.com/",
            "https://www.youtube.com/@channel",
            "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ;rm",
            "https://youtu.be/",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://example.com/youtu.be/dQw4w9WgXcQ",
            "https://vimeo.com/123",
        ] {
            assert_eq!(video_id(url), None, "{url}");
        }
    }

    #[test]
    fn the_start_comes_from_t_or_start() {
        let at = |url| start_ms(url);
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=42"), Some(42_000));
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=42s"), Some(42_000));
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s"),
            Some(90_000)
        );
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1h2m3s"),
            Some(3_723_000)
        );
        assert_eq!(
            at("https://www.youtube.com/embed/dQw4w9WgXcQ?start=30"),
            Some(30_000)
        );
        assert_eq!(
            at("https://www.youtube.com/watch?v=dQw4w9WgXcQ#t=15"),
            Some(15_000)
        );
        assert_eq!(at("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=0"), None);
        assert_eq!(at("https://youtu.be/dQw4w9WgXcQ?t=soon"), None);
        assert_eq!(
            YouTube::of("https://youtu.be/dQw4w9WgXcQ?t=2m"),
            Some(YouTube {
                id: ID.into(),
                start_ms: 120_000
            })
        );
    }

    #[test]
    fn yt_dlp_is_asked_for_one_file_of_the_checked_page() {
        let video = YouTube {
            id: ID.into(),
            start_ms: 5_000,
        };
        assert_eq!(
            arguments(&video),
            [
                "--no-playlist",
                "--no-warnings",
                "--no-config",
                "-f",
                FORMAT,
                "-g",
                "--",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            ]
        );
    }

    #[test]
    fn yt_dlp_is_found_where_chosen_then_beside_backcord_then_on_the_path() {
        let chosen = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        let on_path = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([on_path.path()]).unwrap();
        assert_eq!(find(None, Some(beside.path()), Some(&path)), None);
        std::fs::write(on_path.path().join(NAME), "").unwrap();
        assert_eq!(
            find(None, Some(beside.path()), Some(&path)),
            Some(on_path.path().join(NAME))
        );
        std::fs::write(beside.path().join(NAME), "").unwrap();
        assert_eq!(
            find(None, Some(beside.path()), Some(&path)),
            Some(beside.path().join(NAME))
        );
        // A chosen place that doesn't hold it finds none, rather than
        // another copy.
        assert_eq!(
            find(Some(chosen.path()), Some(beside.path()), Some(&path)),
            None
        );
        let file = chosen.path().join("my-yt-dlp");
        std::fs::write(&file, "").unwrap();
        assert_eq!(
            find(Some(&file), Some(beside.path()), Some(&path)),
            Some(file)
        );
        std::fs::write(chosen.path().join(NAME), "").unwrap();
        assert_eq!(
            find(Some(chosen.path()), None, None),
            Some(chosen.path().join(NAME))
        );
    }

    /// A fake yt-dlp: a shell script that writes its arguments to a file
    /// beside it, then runs `body`.
    #[cfg(unix)]
    fn fake(folder: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = folder.join("yt-dlp");
        let said = folder.join("arguments");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{body}\n",
                said.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn yt_dlp_gives_the_address_of_the_file_that_plays() {
        let folder = tempfile::tempdir().unwrap();
        let program = fake(
            folder.path(),
            "echo 'https://rr1.googlevideo.com/videoplayback?itag=18&id=1'",
        );
        let video = YouTube::of("https://youtu.be/dQw4w9WgXcQ?t=7").unwrap();
        assert_eq!(
            resolve(&program, &video).await.as_deref(),
            Ok("https://rr1.googlevideo.com/videoplayback?itag=18&id=1")
        );
        let said = std::fs::read_to_string(folder.path().join("arguments")).unwrap();
        assert_eq!(said.lines().collect::<Vec<_>>(), arguments(&video));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failing_or_missing_yt_dlp_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let video = YouTube::of("https://youtu.be/dQw4w9WgXcQ").unwrap();
        let program = fake(folder.path(), "echo 'ERROR: Video unavailable' >&2; exit 1");
        assert_eq!(resolve(&program, &video).await, Err(FAILED));
        let program = fake(folder.path(), "echo 'not an address'");
        assert_eq!(resolve(&program, &video).await, Err(FAILED));
        assert_eq!(
            resolve(&folder.path().join("nothing"), &video).await,
            Err(MISSING)
        );
    }
}
