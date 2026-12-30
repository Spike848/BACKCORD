//! Downloads a release and puts it in place of the running program, when a
//! person presses Update and restart in Settings' About page.
//!
//! Only two installs replace themselves, because only they own their files:
//!
//! - **A Linux AppImage** is one file the person can write to. The release's
//!   AppImage is downloaded next to it, checked against the release's
//!   `SHA256SUMS.txt` once that file's signature is ([`super::signature`]),
//!   started once with `--smoke-test` to see that it runs on
//!   this computer, and renamed over the old file, which is atomic on one
//!   filesystem. The running copy keeps working from the file it has open.
//! - **Windows' installer** put the program in a folder with its uninstaller
//!   beside it. The release's installer is downloaded to the temporary folder
//!   and checked; after BACKCORD has quit, a hidden `cmd` runs it silently,
//!   waits, and starts the program again, as a silent Inno Setup run starts
//!   nothing itself.
//!
//! - **Windows' portable ZIP** is a program the person unpacked into a folder
//!   they can write to. The release's ZIP is downloaded to the temporary folder
//!   and checked, its program unpacked beside the running one, and, once
//!   BACKCORD has quit, the running file renamed aside (Windows allows that of
//!   a running program) and the new one put in its place, then started. A
//!   release that carries the program alone as well ([`super::packed`])
//!   is updated to from that smaller file, and from the ZIP when it can't be
//!   used.
//!
//! Every other copy (a package manager's, Flatpak, a build from source) is
//! left alone, with the reason. A release file is streamed to disk in
//! chunks, hashed as it arrives, and used only when its SHA-256 matches the sum
//! the release published and signed; a failure at any step leaves the old program
//! running and the downloaded file removed.

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_core::runtime::BackgroundRuntime;
use sha2::{Digest, Sha256};

use super::{Asset, Release, Source, signature};

/// The environment variable that tells a program an update put in place which
/// version it came from, for "Go back one version": that one can't note it,
/// as the update may still fail once it's gone (`go_back::came_from`).
pub const UPDATED_FROM: &str = "BACKCORD_UPDATED_FROM";

/// What an update will replace, and with which of the release's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The AppImage at this path.
    AppImage { asset: Asset, current: PathBuf },
    /// The installed program at this path.
    Installer { asset: Asset, program: PathBuf },
    /// The unpacked program at this path, which the release's replaces:
    /// `asset` is the ZIP, or the smaller packed program where the release
    /// has one, with the ZIP in `zip` for when that one can't be used.
    Portable {
        asset: Asset,
        zip: Option<Asset>,
        program: PathBuf,
    },
}

impl Target {
    pub fn asset(&self) -> &Asset {
        match self {
            Target::AppImage { asset, .. }
            | Target::Installer { asset, .. }
            | Target::Portable { asset, .. } => asset,
        }
    }

    /// Where the download goes until it is checked: beside the AppImage, so the
    /// rename stays on one filesystem; in the temporary folder for the installer.
    /// Each attempt (`progress`'s) has its own file: with one name for all, a
    /// cancelled attempt's late removal used to take the next attempt's file.
    pub fn part(&self, progress: &Progress) -> PathBuf {
        let attempt = progress.id();
        match self {
            Target::AppImage { current, .. } => {
                current.with_file_name(format!("{UPDATE}{attempt}.part"))
            }
            Target::Installer { asset, .. } | Target::Portable { asset, .. } => {
                std::env::temp_dir()
                    .join(DOWNLOADS)
                    .join(format!("{}.{attempt}.part", asset.name))
            }
        }
    }
}

/// What this build's release files are named with after the version: the
/// Matrix (full) preview's, or nothing for the release. An update installs
/// its own flavour's file and never another's.
pub const FLAVOUR: &str = if cfg!(feature = "matrix") {
    "-full-preview"
} else {
    ""
};

/// Every flavour's suffix but the release's, which has none.
const FLAVOURS: [&str; 1] = ["-full-preview"];

/// Whether a release file `name` is `flavour`'s file for this platform,
/// whose names end in `platform`: `BACKCORD-0.5.0-x86_64.AppImage` is the
/// release's and `BACKCORD-0.5.0-full-preview-x86_64.AppImage` the full
/// preview's, though both end the same.
fn of_flavour(name: &str, platform: &str, flavour: &str) -> bool {
    let Some(stem) = name.strip_suffix(platform) else {
        return false;
    };
    let named = FLAVOURS
        .into_iter()
        .find(|known| stem.ends_with(known))
        .unwrap_or("");
    named == flavour
}

/// The release's packed Windows program of `flavour`, smaller than its ZIP.
/// Releases before 1.9.9 have none.
fn packed_of<'a>(release: &'a Release, flavour: &str) -> Option<&'a Asset> {
    release
        .assets
        .iter()
        .find(|asset| of_flavour(&asset.name, "-windows-x64.update", flavour))
}

/// The release's file for this install, of this build's `flavour`. The
/// reason it has none is the text About shows beside Update and restart's
/// absence.
pub fn target_for(
    release: &Release,
    source: Source,
    program: &Path,
    appimage: Option<&Path>,
    flavour: &str,
) -> Result<Target, String> {
    // On Windows, an installed copy without the installer's uninstaller
    // beside it (unpacked into Program Files by hand), or a release that
    // publishes no installer, updates as a portable copy does, from the
    // ZIP: the program is swapped in place, as long as its folder can be
    // written to.
    let source = if source == Source::Installer && cfg!(all(windows, target_arch = "x86_64")) {
        let uninstaller = program
            .parent()
            .is_some_and(|folder| folder.join("unins000.exe").is_file());
        let installer = release
            .assets
            .iter()
            .any(|asset| of_flavour(&asset.name, "-windows-x64-setup.exe", flavour));
        if uninstaller && installer {
            Source::Installer
        } else {
            Source::Other
        }
    } else {
        source
    };
    let suffix = match source {
        Source::AppImage if cfg!(target_arch = "x86_64") => "-x86_64.AppImage",
        Source::Installer if cfg!(target_arch = "x86_64") => "-windows-x64-setup.exe",
        Source::AppImage | Source::Installer => {
            return Err("There's no download for your system yet.".into());
        }
        Source::Manager(name) => return Err(format!("{name} updates this copy.")),
        Source::Other if cfg!(all(windows, target_arch = "x86_64")) => "-windows-x64.zip",
        Source::Other => {
            return Err(
                "This copy can't update itself. Get the new version from the release page.".into(),
            );
        }
    };
    let asset = release
        .assets
        .iter()
        .find(|asset| of_flavour(&asset.name, suffix, flavour))
        .ok_or_else(|| match source {
            Source::Installer => "There's no Windows installer for this version yet.".to_owned(),
            Source::Other => "There's no Windows download for this version yet.".to_owned(),
            _ => "There's no AppImage for this version yet.".to_owned(),
        })?
        .clone();
    sums_of(release).ok_or("This release doesn't publish SHA256SUMS.txt.")?;
    signature_of(release).ok_or(UNSIGNED)?;
    match source {
        Source::AppImage => {
            let current = appimage
                .ok_or("The AppImage's own path isn't known.")?
                .to_path_buf();
            let folder = current.parent().ok_or("The AppImage has no folder.")?;
            if !writable(folder) {
                return Err("BACKCORD can't write to the AppImage's folder.".into());
            }
            Ok(Target::AppImage { asset, current })
        }
        Source::Other => {
            let folder = program.parent().ok_or("BACKCORD has no folder.")?;
            if !writable(folder) {
                return Err("BACKCORD can't write to its own folder.".into());
            }
            let (asset, zip) = match packed_of(release, flavour) {
                Some(packed) => (packed.clone(), Some(asset)),
                None => (asset, None),
            };
            Ok(Target::Portable {
                asset,
                zip,
                program: program.to_path_buf(),
            })
        }
        _ => {
            let folder = program.parent().ok_or("BACKCORD has no folder.")?;
            // The installer left its uninstaller there; a folder without one
            // was unpacked by hand or installed by something else.
            if !folder.join("unins000.exe").is_file() {
                return Err(
                    "This copy can't update itself. Get the new version from the release page."
                        .into(),
                );
            }
            if !writable(folder) {
                return Err("BACKCORD can't write to its own folder.".into());
            }
            Ok(Target::Installer {
                asset,
                program: program.to_path_buf(),
            })
        }
    }
}

/// [`target_for`] for the running program.
pub fn target(release: &Release) -> Result<Target, String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    // Only the AppImage this program runs from, not one that started it.
    #[cfg(target_os = "linux")]
    let appimage = crate::desktop_entry::appimage(&program);
    #[cfg(not(target_os = "linux"))]
    let appimage: Option<PathBuf> = None;
    let mut source = super::source();
    // An install the person put in a folder of their choosing is still the
    // installer's, which its uninstaller beside the program shows.
    if cfg!(windows)
        && source == Source::Other
        && program
            .parent()
            .is_some_and(|folder| folder.join("unins000.exe").is_file())
    {
        source = Source::Installer;
    }
    target_for(release, source, &program, appimage.as_deref(), FLAVOUR)
}

/// Whether a file can be made in `folder`.
fn writable(folder: &Path) -> bool {
    tempfile::Builder::new()
        .prefix(".backcord-write-test")
        .tempfile_in(folder)
        .is_ok()
}

/// The sums the release published for its files.
fn sums_of(release: &Release) -> Option<&Asset> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == "SHA256SUMS.txt")
}

/// The signature of the release's sums.
fn signature_of(release: &Release) -> Option<&Asset> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == signature::FILE)
}

/// Why a release without a signature isn't installed.
const UNSIGNED: &str = "This release isn't signed, so it can't be installed from here.";

/// Reads `sha256sum`'s output: a hash, then the file's name, which a `*`
/// marks as read in binary mode.
fn parse_sums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (hash, name) = line.split_once(char::is_whitespace)?;
            let name = name.trim_start().trim_start_matches('*');
            (hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) && !name.is_empty())
                .then(|| (name.to_owned(), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// Where an update has got to, for About's progress line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Starting,
    Downloading,
    Testing,
    Installing,
}

/// Progress the update task writes and About reads on a timer, so no event
/// loop call comes from the download.
pub struct Progress {
    stage: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    /// Which attempt this is, naming its download ([`Target::part`]).
    attempt: u64,
}

impl Default for Progress {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            stage: AtomicU8::new(Stage::Starting as u8),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            attempt: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }
}

/// The stage a cancelled update is left at, which no other stage follows.
const CANCELLED: u8 = 4;

impl Progress {
    /// What names this attempt's files: this process, as two windows may
    /// update one copy, and the attempt.
    fn id(&self) -> String {
        format!("{}-{}", std::process::id(), self.attempt)
    }

    /// Moves on to `stage`, unless the update was cancelled. Cancel used to
    /// race the step after the download: it stopped the task while the
    /// blocking rename or unpacking went on, so a cancelled update could
    /// still replace the AppImage.
    fn stage(&self, stage: Stage) -> Result<(), String> {
        self.stage
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |now| {
                (now != CANCELLED).then_some(stage as u8)
            })
            .map(drop)
            .map_err(|_| "The update was cancelled.".to_owned())
    }

    /// Cancels the update while it is starting or downloading, and says
    /// whether it did: once the download is being tried or put in place, the
    /// update goes on, and every later stage fails after a cancel.
    pub fn cancel(&self) -> bool {
        self.stage
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |now| {
                (now == Stage::Starting as u8 || now == Stage::Downloading as u8)
                    .then_some(CANCELLED)
            })
            .is_ok()
    }

    /// The stage now, and how much of the download is done (0 to 1), or
    /// nothing when it isn't known.
    pub fn read(&self) -> (Stage, Option<f32>) {
        let stage = match self.stage.load(Ordering::Relaxed) {
            1 => Stage::Downloading,
            2 => Stage::Testing,
            3 => Stage::Installing,
            _ => Stage::Starting,
        };
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed);
        let fraction = (total > 0).then(|| (done as f64 / total as f64).min(1.0) as f32);
        (stage, fraction)
    }
}

/// Reads a small file of the release's, the sums or their signature, whole;
/// one over `limit` bytes isn't the release's.
async fn fetch_small(client: &reqwest::Client, url: &str, limit: u64) -> Result<String, String> {
    const TOO_LARGE: &str = "The release's sums are too large to be right.";
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(super::plain)?;
    if response
        .content_length()
        .is_some_and(|length| length > limit)
    {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(super::plain)? {
        if (bytes.len() + chunk.len()) as u64 > limit {
            return Err(TOO_LARGE.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| "The release's sums aren't text.".to_owned())
}

/// Why a file of the release's wasn't brought here.
#[derive(Debug)]
pub enum Failed {
    /// This file is at fault: another of the release's may do.
    File(String),
    /// Nothing else would do either: no network, a full disk, a cancel.
    Update(String),
}

impl Failed {
    pub fn words(self) -> String {
        match self {
            Failed::File(why) | Failed::Update(why) => why,
        }
    }

    /// GitHub answered with something else than the file, or didn't answer.
    /// One that limits this network isn't asked for a larger file.
    fn asked(error: reqwest::Error) -> Self {
        let this_file = error
            .status()
            .is_some_and(|status| !matches!(status.as_u16(), 403 | 429));
        let words = super::plain(error);
        if this_file {
            Failed::File(words)
        } else {
            Failed::Update(words)
        }
    }

    fn disk(error: std::io::Error) -> Self {
        Failed::Update(error.to_string())
    }
}

/// How long a download that was cut off waits before it's asked for again,
/// each time; after the last it fails.
#[cfg(not(test))]
const AGAIN: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
#[cfg(test)]
const AGAIN: [Duration; 4] = [Duration::from_millis(10); 4];

/// What a server answered to a file cut off, asked for from there on.
enum Rest {
    /// What's missing.
    Follows(reqwest::Response),
    /// The file from its beginning: it doesn't send parts.
    Whole(reqwest::Response),
    /// Another part, which is no use: it's asked for whole.
    Other,
}

/// Asks for `url`, `length` bytes long, from its `written`th byte on.
async fn rest(
    client: &reqwest::Client,
    url: &str,
    written: u64,
    length: u64,
) -> Result<Rest, reqwest::Error> {
    use reqwest::{StatusCode, header};
    let mut request = client.get(url);
    if written > 0 {
        request = request.header(header::RANGE, format!("bytes={written}-"));
    }
    let response = request.send().await?.error_for_status()?;
    if response.status() != StatusCode::PARTIAL_CONTENT {
        return Ok(Rest::Whole(response));
    }
    let follows = response
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|range| range.to_str().ok())
        .is_some_and(|range| follows(range, written, length));
    Ok(if follows {
        Rest::Follows(response)
    } else {
        Rest::Other
    })
}

/// Whether a `Content-Range`, as `bytes 90-99/100`, starts at `written` in a
/// file of `length` bytes.
fn follows(range: &str, written: u64, length: u64) -> bool {
    range
        .strip_prefix("bytes ")
        .and_then(|range| range.split_once('/'))
        .is_some_and(|(part, whole)| {
            part.split_once('-')
                .is_some_and(|(start, _)| start.parse::<u64>().is_ok_and(|at| at == written))
                && (whole == "*" || whole.parse::<u64>().is_ok_and(|all| all == length))
        })
}

/// Downloads `url` to `to` a chunk at a time, hashing as it goes; returns the
/// SHA-256 as lower-case hex, and the file, at its start. Cut off, it goes on
/// from where it was, or from its beginning where the server sends no parts,
/// a few times: the sum, over all that was written, still decides whether
/// it's the release's.
async fn download(
    client: &reqwest::Client,
    url: &str,
    to: &Path,
    expected_size: u64,
    progress: &Progress,
) -> Result<(String, File), Failed> {
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(Failed::asked)?;
    // Without it, one cut off can't be told from one that ended.
    let length = response.content_length();
    progress
        .total
        .store(length.unwrap_or(expected_size), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(Failed::disk)?;
    }
    let mut file = open_part(to).map_err(Failed::disk)?;
    let mut hasher = Sha256::new();
    // No release of BACKCORD comes near this: a download that runs on is
    // stopped rather than filling the disk.
    const MOST: u64 = 512 << 20;
    let mut written = 0u64;
    let mut again = AGAIN.iter();
    loop {
        let read = response.chunk().await;
        let chunk = match (read, length) {
            (Ok(Some(chunk)), _) => chunk,
            (Ok(None), _) => break,
            (Err(error), None) => return Err(Failed::asked(error)),
            (Err(mut cut), Some(length)) => {
                response = loop {
                    let Some(pause) = again.next() else {
                        return Err(Failed::asked(cut));
                    };
                    tracing::info!(written, length, error = %cut, "the download was cut off");
                    tokio::time::sleep(*pause).await;
                    let whole = match rest(client, url, written, length).await {
                        Ok(Rest::Follows(response)) => break response,
                        Ok(Rest::Whole(response)) => Some(response),
                        Ok(Rest::Other) => None,
                        // It won't have it a moment later either.
                        Err(error) if error.status().is_some_and(|s| s.is_client_error()) => {
                            return Err(Failed::asked(error));
                        }
                        Err(error) => {
                            cut = error;
                            continue;
                        }
                    };
                    file.set_len(0).map_err(Failed::disk)?;
                    file.seek(SeekFrom::Start(0)).map_err(Failed::disk)?;
                    hasher = Sha256::new();
                    written = 0;
                    progress.done.store(0, Ordering::Relaxed);
                    if let Some(whole) = whole {
                        break whole;
                    }
                };
                continue;
            }
        };
        written += chunk.len() as u64;
        if written > MOST {
            return Err(Failed::File(
                "The download is far bigger than a release, so it was stopped.".into(),
            ));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(Failed::disk)?;
        progress
            .done
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    file.sync_all().map_err(Failed::disk)?;
    file.seek(SeekFrom::Start(0)).map_err(Failed::disk)?;
    Ok((hex(&hasher.finalize()), file))
}

/// A download whose SHA-256, `sum`, is among the release's signed ones, open
/// since it was written: what's unpacked is what was checked, whatever
/// becomes of its name meanwhile.
struct Checked {
    file: File,
    sum: String,
}

/// Opens `path` anew, to write to and read back. Windows lets no other
/// program write to it while it's open; it can be renamed and removed.
fn open_part(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path)
}

/// Bytes as lower-case hexadecimal.
pub(super) fn hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// How long the new program's start-up check may take.
const TRY_OUT_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// What a start-up check that didn't fail says of the new program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tried {
    Passed,
    /// It started, and was stopped before it had finished: a slow disk, or an
    /// antivirus reading the whole program first. It may be good or not.
    OutOfTime,
}

/// Runs the new program's `--smoke-test`, an AppImage's or a portable copy's,
/// to see that it starts here, giving up after [`TRY_OUT_LIMIT`]. The error is
/// that it wouldn't start or didn't pass.
fn smoke_test(program: &Path) -> Result<Tried, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }
    let mut child = std::process::Command::new(program)
        .arg("--smoke-test")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("The new version wouldn't start: {error}."))?;
    wait_for_check(&mut child, TRY_OUT_LIMIT)
}

/// Waits for a start-up check to end, and stops it after `limit`.
fn wait_for_check(
    child: &mut std::process::Child,
    limit: std::time::Duration,
) -> Result<Tried, String> {
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(Tried::Passed),
            Ok(Some(_)) => return Err("The new version didn't pass its start-up check.".into()),
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(Tried::OutOfTime);
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// What [`prepare`] left ready, for the program to finish once it has quit.
#[derive(Debug, PartialEq, Eq)]
pub enum Prepared {
    /// The AppImage was replaced; start this file.
    #[cfg_attr(
        not(unix),
        allow(dead_code, reason = "only the Linux AppImage replaces itself")
    )]
    Replaced(PathBuf),
    /// The installer is checked and waiting; running it replaces the program.
    /// `sum` is its SHA-256, checked again just before.
    Installer {
        installer: PathBuf,
        sum: String,
        program: PathBuf,
    },
    /// The portable program `new` waits beside `program`, to take its place
    /// as `named`: `program`'s name with the new version in it, where it
    /// had one ([`versioned_name`]).
    Portable {
        new: PathBuf,
        program: PathBuf,
        named: PathBuf,
    },
}

/// Downloads `target`'s file, checks it against the release's sums, and gets
/// it ready: an AppImage is tested and put in place, an installer waits. On a
/// failure the downloaded file is removed.
pub async fn prepare(
    runtime: &BackgroundRuntime,
    client: &reqwest::Client,
    release: &Release,
    target: &Target,
    progress: Arc<Progress>,
) -> Result<Prepared, String> {
    let part = target.part(&progress);
    let attempt = Attempt {
        runtime,
        client,
        release,
        part: &part,
        progress: &progress,
        try_out: smoke_test,
    };
    let result = attempt.prepare(target).await;
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// One try at getting a release's file ready.
struct Attempt<'a> {
    runtime: &'a BackgroundRuntime,
    client: &'a reqwest::Client,
    release: &'a Release,
    /// Where the download goes ([`Target::part`]).
    part: &'a Path,
    progress: &'a Progress,
    /// Starts the new program once to see that it runs here: [`smoke_test`].
    try_out: fn(&Path) -> Result<Tried, String>,
}

impl Attempt<'_> {
    async fn prepare(&self, target: &Target) -> Result<Prepared, String> {
        self.progress.stage(Stage::Starting)?;
        let sums = sums_of(self.release).ok_or("This release doesn't publish SHA256SUMS.txt.")?;
        let signed = signature_of(self.release).ok_or(UNSIGNED)?;
        // Together, as neither needs the other to be asked for. Nothing is
        // read of the sums before the signature says they're the release's.
        let (sums, signed) = futures_util::future::try_join(
            fetch_small(self.client, &sums.url, 1 << 20),
            fetch_small(self.client, &signed.url, signature::LIMIT),
        )
        .await?;
        signature::verify(&signature::KEYS, sums.as_bytes(), &signed, self.release)?;
        self.bring(target, &parse_sums(&sums)).await
    }

    /// Downloads `asset` and checks it against `sums`, the release's signed
    /// ones.
    async fn fetch(
        &self,
        sums: &HashMap<String, String>,
        asset: &Asset,
    ) -> Result<Checked, Failed> {
        let expected = sums.get(&asset.name).ok_or_else(|| {
            Failed::File(format!(
                "The download of {} couldn't be verified, so it wasn't installed.",
                asset.name
            ))
        })?;
        self.progress
            .stage(Stage::Downloading)
            .map_err(Failed::Update)?;
        let (sum, file) = download(
            self.client,
            &asset.url,
            self.part,
            asset.size,
            self.progress,
        )
        .await?;
        if &sum != expected {
            return Err(Failed::File(format!(
                "{} doesn't match the sum the release published.",
                asset.name
            )));
        }
        Ok(Checked { file, sum })
    }

    /// Downloads the release's file, checks it against `sums`, which are
    /// signed, and gets it ready.
    async fn bring(
        &self,
        target: &Target,
        sums: &HashMap<String, String>,
    ) -> Result<Prepared, String> {
        let mut asset = target.asset();
        if let Target::Portable {
            zip: Some(zip),
            program,
            ..
        } = target
        {
            let packed = match self.fetch(sums, asset).await {
                Ok(checked) => {
                    self.unpack_aside(checked, program, super::packed::unpack)
                        .await
                }
                Err(failed) => Err(failed),
            };
            match packed {
                Ok(new) => return self.portable(new, program),
                Err(Failed::Update(why)) => return Err(why),
                Err(Failed::File(why)) => {
                    tracing::warn!(%why, "the smaller update can't be used; the ZIP is downloaded");
                    // How much of the ZIP is done isn't known until it's asked for.
                    self.progress.total.store(0, Ordering::Relaxed);
                    asset = zip;
                }
            }
        }
        let checked = self.fetch(sums, asset).await.map_err(Failed::words)?;
        match target {
            Target::AppImage { current, .. } => {
                // Past this, Cancel does nothing: the rename below is never begun
                // for an update cancelled, nor an update cancelled once it has.
                self.progress.stage(Stage::Testing)?;
                // Linux runs no file that's open for writing.
                drop(checked);
                #[cfg(unix)]
                {
                    let (new, to) = (self.part.to_path_buf(), current.clone());
                    let try_out = self.try_out;
                    self.runtime
                        .spawn_blocking(move || {
                            // The rename keeps no old program to go back to, so
                            // one that wasn't seen to run isn't put there.
                            if try_out(&new)? == Tried::OutOfTime {
                                return Err(
                                    "The new version's start-up check took too long.".to_owned()
                                );
                            }
                            // The same folder, so the rename is atomic: the old
                            // program is there or the new one, never half of either.
                            std::fs::rename(&new, &to).map_err(|error| error.to_string())
                        })
                        .await
                        .map_err(|_| "The update stopped partway.".to_owned())??;
                    self.progress.stage(Stage::Installing)?;
                    Ok(Prepared::Replaced(current.clone()))
                }
                #[cfg(not(unix))]
                {
                    let _ = current;
                    Err("AppImages are for Linux.".into())
                }
            }
            Target::Portable { program, .. } => {
                let new = self
                    .unpack_aside(checked, program, |archive, new| {
                        unpack_program(archive, new).map_err(Failed::File)
                    })
                    .await
                    .map_err(Failed::words)?;
                self.portable(new, program)
            }
            Target::Installer { asset, program } => {
                self.progress.stage(Stage::Installing)?;
                // A name of this attempt's own: another window's update may be
                // running its installer.
                let name = asset.name.strip_suffix(".exe").unwrap_or(&asset.name);
                let installer = self
                    .part
                    .with_file_name(format!("{name}.{}.exe", self.progress.id()));
                std::fs::rename(self.part, &installer).map_err(|error| error.to_string())?;
                Ok(Prepared::Installer {
                    installer,
                    sum: checked.sum,
                    program: program.clone(),
                })
            }
        }
    }

    /// Unpacks the program in `checked` with `unpack` to where it waits beside
    /// `program`, which it returns, removes the download, and tries the
    /// new program out.
    async fn unpack_aside(
        &self,
        checked: Checked,
        program: &Path,
        unpack: fn(&File, &Path) -> Result<(), Failed>,
    ) -> Result<PathBuf, Failed> {
        self.progress
            .stage(Stage::Testing)
            .map_err(Failed::Update)?;
        let new = program.with_file_name(format!("{UPDATE}{}.exe", self.progress.id()));
        let (download, try_out) = (self.part.to_path_buf(), self.try_out);
        self.runtime
            .spawn_blocking(move || -> Result<PathBuf, Failed> {
                let unpacked = unpack(&checked.file, &new);
                drop(checked);
                let _ = std::fs::remove_file(&download);
                unpacked?;
                // Another file of the release's holds the same program.
                let tried = try_out(&new).map_err(|why| {
                    let _ = std::fs::remove_file(&new);
                    Failed::Update(why)
                })?;
                // A slow computer isn't a bad program, and would refuse every
                // update: [`put_in_place`] keeps the old one until this starts.
                if tried == Tried::OutOfTime {
                    tracing::warn!("the new version's start-up check ran out of time; going on");
                }
                Ok(new)
            })
            .await
            .map_err(|_| Failed::Update("The update stopped partway.".to_owned()))?
    }

    /// The portable update whose program waits at `new`, ready to be swapped in.
    fn portable(&self, new: PathBuf, program: &Path) -> Result<Prepared, String> {
        self.progress.stage(Stage::Installing)?;
        Ok(Prepared::Portable {
            new,
            program: program.to_path_buf(),
            named: versioned_name(program, self.release.tag.trim_start_matches('v')),
        })
    }
}

/// What starts the names of an update's files beside the program: the new
/// program's, `.backcord-update-PID-N.exe`, and an AppImage's download.
const UPDATE: &str = ".backcord-update-";
/// Where versions before 1.9.9 had the new program wait.
const NEW_PROGRAM: &str = ".backcord-update.exe";
/// Where the running program goes aside for it.
const OLD_PROGRAM: &str = ".backcord-old.exe";
/// The most a program in the ZIP, or packed alone, may unpack to.
pub const LARGEST_PROGRAM: u64 = 1 << 30;

/// Unpacks the ZIP's program, `BACKCORD.exe` or else its one program, to
/// `to`: at the top, or in the one folder the release's ZIP keeps all in,
/// `BACKCORD-0.5.0-windows-x64/`.
fn unpack_program(archive: &File, to: &Path) -> Result<(), String> {
    let unreadable =
        |error: zip::result::ZipError| format!("The update's ZIP can't be read: {error}");
    let mut zip = zip::ZipArchive::new(archive).map_err(unreadable)?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .map(|name| name.to_string())
        .collect();
    // Its file name, for an entry at the top or one folder down.
    let file_name = |name: &str| -> Option<String> {
        let name = name.replace('\\', "/");
        match name.split('/').collect::<Vec<_>>().as_slice() {
            [file] | [_, file] if file.to_ascii_lowercase().ends_with(".exe") => {
                Some((*file).to_owned())
            }
            _ => None,
        }
    };
    let programs: Vec<(&String, String)> = names
        .iter()
        .filter_map(|name| file_name(name).map(|file| (name, file)))
        .collect();
    let name: String = (*programs
        .iter()
        .find(|(_, file)| file.eq_ignore_ascii_case("BACKCORD.exe"))
        .map(|(name, _)| name)
        .or_else(|| (programs.len() == 1).then(|| &programs[0].0))
        .ok_or("The update's ZIP has no BACKCORD.exe.")?)
    .clone();
    let mut entry = zip.by_name(&name).map_err(unreadable)?;
    if entry.size() > LARGEST_PROGRAM {
        return Err("The update's program is too large.".into());
    }
    let _ = std::fs::remove_file(to);
    let mut out = std::fs::File::create(to).map_err(|error| error.to_string())?;
    let copied = std::io::copy(&mut (&mut entry).take(LARGEST_PROGRAM + 1), &mut out);
    let written = copied.map_err(|error| error.to_string());
    let result = written.and_then(|written| {
        if written == entry.size() {
            out.sync_all().map_err(|error| error.to_string())
        } else {
            Err("The update's program didn't unpack whole.".into())
        }
    });
    if result.is_err() {
        drop(out);
        let _ = std::fs::remove_file(to);
    }
    result
}

/// Where a portable update puts the new program: `program`'s name with
/// the version in it, such as `BACKCORD-1.3.1-windows-x64.exe`, made
/// `version`'s, so the file says which it is. A name without a version
/// (`BACKCORD.exe`), a `version` that isn't one, or a name another file
/// already has keeps `program`.
pub fn versioned_name(program: &Path, version: &str) -> PathBuf {
    let Some(name) = program.file_name().and_then(|name| name.to_str()) else {
        return program.to_path_buf();
    };
    if version_at(version, 0) != Some(version.len()) {
        return program.to_path_buf();
    }
    let found = name
        .char_indices()
        .filter(|&(at, _)| at == 0 || !name.as_bytes()[at - 1].is_ascii_digit())
        .find_map(|(at, _)| version_at(name, at).map(|end| (at, end)));
    let Some((start, end)) = found else {
        return program.to_path_buf();
    };
    let named = program.with_file_name(format!("{}{version}{}", &name[..start], &name[end..]));
    if named != program && named.exists() {
        return program.to_path_buf();
    }
    named
}

/// Where a version, digits in at least three parts split by dots, that
/// starts at `at` in `text` ends.
fn version_at(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut end = at + digits(at);
    if end == at {
        return None;
    }
    let mut parts = 1;
    while bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
        end += 1 + digits(end + 1);
        parts += 1;
    }
    (parts >= 3).then_some(end)
}

/// Puts a portable update's program `new` in place of `program`, as
/// `named`, once BACKCORD has quit: the running file is renamed aside, which
/// Windows allows, and put back if the new one can't take its place. Returns
/// where the old one is, which the error says too: under its own name, with
/// `new` removed, or still aside, with `new` kept, if it can't be put back.
pub fn swap_in(new: &Path, program: &Path, named: &Path) -> Result<PathBuf, NotInPlace> {
    swap_in_by(rename_soon, new, program, named)
}

/// Renames a file: [`rename_soon`].
type Rename = fn(&Path, &Path) -> std::io::Result<()>;

/// [`swap_in`], renaming with `rename`.
fn swap_in_by(
    rename: Rename,
    new: &Path,
    program: &Path,
    named: &Path,
) -> Result<PathBuf, NotInPlace> {
    let stays = |why: String| {
        let _ = std::fs::remove_file(new);
        NotInPlace {
            why,
            old: program.to_path_buf(),
        }
    };
    let mut old = program.with_file_name(OLD_PROGRAM);
    // An old program that can't be removed (a second BACKCORD still runs
    // from it) is left, and this one moves aside under a name of its own.
    if std::fs::remove_file(&old).is_err() && old.exists() {
        old = program.with_file_name(format!(".backcord-old-{}.exe", std::process::id()));
    }
    rename(program, &old)
        .map_err(|error| stays(format!("could not move the old program: {error}")))?;
    let Err(error) = rename(new, named) else {
        return Ok(old);
    };
    let why = format!("could not put the new program in place: {error}");
    Err(match rename(&old, program) {
        Ok(()) => stays(why),
        Err(error) => NotInPlace {
            why: format!("{why}; the old one isn't back under its name: {error}"),
            old,
        },
    })
}

/// Renames `from`, tried for two seconds where Windows says it's in use: an
/// antivirus often looks at a program that just ran.
fn rename_soon(from: &Path, to: &Path) -> std::io::Result<()> {
    /// Windows' access denied and sharing violation.
    const IN_USE: [i32; 2] = [5, 32];
    for _ in 0..20 {
        match std::fs::rename(from, to) {
            Err(error)
                if cfg!(windows) && error.raw_os_error().is_some_and(|c| IN_USE.contains(&c)) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            done => return done,
        }
    }
    std::fs::rename(from, to)
}

/// A portable update that didn't go in.
#[derive(Debug, PartialEq, Eq)]
pub struct NotInPlace {
    pub why: String,
    /// The old program, to start again: where it really is, which isn't its
    /// own name if it couldn't be put back.
    pub old: PathBuf,
}

/// Swaps a portable update's program in ([`swap_in`]) and starts it with
/// `start`. One that can't be started (an antivirus took it, a rule
/// blocks it) is taken out again and the old one put back, as nothing would
/// run and the old one would lie hidden.
pub fn put_in_place(
    new: &Path,
    program: &Path,
    named: &Path,
    start: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), NotInPlace> {
    put_in_place_by(rename_soon, new, program, named, start)
}

/// [`put_in_place`], renaming with `rename`.
fn put_in_place_by(
    rename: Rename,
    new: &Path,
    program: &Path,
    named: &Path,
    start: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), NotInPlace> {
    let old = swap_in_by(rename, new, program, named)?;
    let Err(error) = start(named) else {
        return Ok(());
    };
    let why = format!("the new program doesn't start: {error}");
    // One that can't be removed is moved aside, for a later start to remove.
    if std::fs::remove_file(named).is_err() && named.exists() {
        let aside = format!(".backcord-old-{}-new.exe", std::process::id());
        let _ = rename(named, &program.with_file_name(aside));
    }
    // A rename would replace a file still there.
    let back = if program.exists() {
        Err("the new one is in its place".to_owned())
    } else {
        rename(&old, program).map_err(|error| error.to_string())
    };
    Err(match back {
        Ok(()) => NotInPlace {
            why,
            old: program.to_path_buf(),
        },
        Err(error) => NotInPlace {
            why: format!("{why}; the old one isn't back under its name: {error}"),
            old,
        },
    })
}

/// Gives the running program, on Windows, the name its version calls for
/// ([`versioned_name`]): a copy named for another version, which an update
/// from a version that kept the name left behind, takes its own. Windows
/// allows renaming a running program, but goes on telling this process its
/// old path, which every later `current_exe` (the stream worker's, a
/// restart's, the sign-in entry's) would name in vain: the renamed program
/// is started by `start`, and this one is to end when it returns true. One
/// that can't be started gets its old name back.
pub fn name_for_version(start: impl FnOnce(&Path) -> std::io::Result<()>) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let Ok(program) = std::env::current_exe() else {
        return false;
    };
    let named = versioned_name(&program, env!("CARGO_PKG_VERSION"));
    if named == program {
        return false;
    }
    let started = std::fs::rename(&program, &named).and_then(|()| {
        start(&named).inspect_err(|_| {
            let _ = std::fs::rename(&named, &program);
        })
    });
    if let Err(error) = &started {
        tracing::warn!(%error, "could not name the program for its version");
    }
    started.is_ok()
}

/// The programs updates put aside in `folder`: `.backcord-old.exe`, and
/// those named for the process that moved aside when it couldn't be removed.
fn old_programs(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name == OLD_PROGRAM
                        || (name.starts_with(".backcord-old-") && name.ends_with(".exe"))
                })
        })
        .collect()
}

/// Removes what [`put_in_place`] put aside beside `program`, where the system
/// lets go of a program that runs.
#[cfg(not(windows))]
pub fn remove_aside(program: &Path) {
    if let Some(folder) = program.parent() {
        for old in old_programs(folder) {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Removes the program a portable update put aside, once the old BACKCORD
/// that ran from it has ended: tried for a few seconds, in the background,
/// as what older updates left ([`remove_leftovers`]) is.
pub fn remove_old_program() {
    let Some((program, folder)) = std::env::current_exe().ok().and_then(|program| {
        let folder = program.parent()?.to_path_buf();
        Some((program, folder))
    }) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("backcord-old-program".into())
        .spawn(move || {
            remove_leftovers(
                &std::env::temp_dir().join(DOWNLOADS),
                &folder,
                std::time::SystemTime::now(),
            );
            // The start doesn't wait for the look: a portable program is
            // often in a downloads folder of thousands of files.
            for old in old_programs(&folder) {
                // One that couldn't get its name back runs from there.
                if old == program {
                    continue;
                }
                for _ in 0..40 {
                    match std::fs::remove_file(&old) {
                        Ok(()) => break,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                        Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
                    }
                }
            }
        });
}

/// The folder in the temporary one that holds Windows' downloads.
const DOWNLOADS: &str = "backcord-update";

/// How long what an update left may stay: far longer than a running one
/// takes, or one that's ready waits for a call to end.
const LEFT_FOR: std::time::Duration = std::time::Duration::from_secs(3 * 24 * 60 * 60);

/// Removes what updates cut off halfway (a crash, the power) left for good:
/// in `downloads` a release's part, its installer and the installer's log,
/// and in `folder` the programs unpacked but never put in place.
fn remove_leftovers(downloads: &Path, folder: &Path, now: std::time::SystemTime) {
    let of_an_update = |path: &PathBuf| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.starts_with("BACKCORD-")
                    && [".part", ".exe", ".log"]
                        .iter()
                        .any(|end| name.ends_with(end))
            })
    };
    let of_the_program = |path: &PathBuf| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name == NEW_PROGRAM
                    || (name.starts_with(UPDATE)
                        && (name.ends_with(".exe") || name.ends_with(".part")))
            })
    };
    let files = |folder: &Path| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    let old = |path: &PathBuf| {
        std::fs::symlink_metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > LEFT_FOR)
    };
    files(downloads)
        .filter(of_an_update)
        .chain(files(folder).filter(of_the_program))
        .filter(old)
        .for_each(|path| {
            let _ = std::fs::remove_file(path);
        });
}

/// The command line `cmd` runs on Windows: the installer, silent and waited
/// for, then the program again with the arguments it was started with (the
/// data folder it used, say), then the installer's file removed. `None` when a
/// path or argument holds a character `cmd` would read as more than a name
/// (`"` can't be in a Windows path; `%` would expand a variable). Without a
/// `program`, none starts after it.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows runs an installer")
)]
pub fn windows_command(
    installer: &Path,
    program: Option<&Path>,
    arguments: &[String],
    log: &Path,
) -> Option<String> {
    let quoted = |path: &Path| {
        let text = path.to_str()?;
        (!text.contains(['"', '%', '\r', '\n'])).then(|| format!("\"{text}\""))
    };
    let (installer, log) = (quoted(installer)?, quoted(log)?);
    let mut start = match program {
        Some(program) => format!("& start \"\" {} ", quoted(program)?),
        None => String::new(),
    };
    for argument in arguments.iter().filter(|_| program.is_some()) {
        // A backslash before the closing quote would escape it: `D:\` as the
        // data folder came back as `D:"`.
        let slashes = argument.len() - argument.trim_end_matches('\\').len();
        let text = quoted(Path::new(argument))?;
        start.push_str(text.strip_suffix('"').unwrap_or(&text));
        start.push_str(&"\\".repeat(slashes));
        start.push_str("\" ");
    }
    // Inno Setup's own switches: no pages, no message boxes, no restart, and
    // the running program closed (it has quit already, so it's belt and braces).
    let log_switch = format!("/LOG={log}");
    Some(format!(
        "start \"\" /wait {installer} /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS {log_switch} {start}& del /q {installer}"
    ))
}

/// Opens the file at `path` for reading if its SHA-256 is still `sum`. While
/// it's held open, Windows lets nobody write to it.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows runs an installer")
)]
fn unchanged(path: &Path, sum: &str) -> Result<File, String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut file = options.open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|error| error.to_string())?;
    if hex(&hasher.finalize()) == sum {
        Ok(file)
    } else {
        Err("The installer changed since it was checked.".into())
    }
}

/// Runs the installer once BACKCORD has quit, if its SHA-256 is still `sum`,
/// then starts the program again, when it's given, told that it came from
/// `from` ([`UPDATED_FROM`]).
/// The caller returns right after, so the files can be replaced.
#[cfg(windows)]
pub fn run_installer(
    installer: &Path,
    sum: &str,
    program: Option<&Path>,
    arguments: &[String],
    from: Option<&str>,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// The installer, held until this process ends, by when it runs.
    static HELD: std::sync::OnceLock<File> = std::sync::OnceLock::new();
    let log = installer.with_extension("log");
    let line = windows_command(installer, program, arguments, &log)
        .ok_or("The update's path has a character the installer can't be started with.")?;
    HELD.set(unchanged(installer, sum)?).ok();
    // `/S` makes `cmd` strip the outer quotes only, leaving the inner ones.
    let mut command = std::process::Command::new(backcord_core::system_program::system("cmd.exe"));
    if let Some(from) = from {
        command.env(UPDATED_FROM, from);
    }
    command
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{line}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Only Windows has an installer to run.
#[cfg(not(windows))]
pub fn run_installer(
    _: &Path,
    _: &str,
    _: Option<&Path>,
    _: &[String],
    _: Option<&str>,
) -> Result<(), String> {
    Err("Installers are for Windows.".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_portable_programs_name_takes_the_new_version() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        let named = |name: &str, version: &str| {
            super::versioned_name(&at(name), version)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(
            named("BACKCORD-1.3.1-windows-x64.exe", "1.3.2"),
            "BACKCORD-1.3.2-windows-x64.exe"
        );
        assert_eq!(
            named("BACKCORD 1.2.10.exe", "1.10.0"),
            "BACKCORD 1.10.0.exe"
        );
        assert_eq!(named("BACKCORD.exe", "1.3.2"), "BACKCORD.exe");
        assert_eq!(
            named("x64-1.3.exe", "1.3.2"),
            "x64-1.3.exe",
            "two parts aren't one"
        );
        assert_eq!(named("BACKCORD-1.3.1.exe", "nightly"), "BACKCORD-1.3.1.exe");
        std::fs::write(at("BACKCORD-1.3.2.exe"), b"another copy").unwrap();
        assert_eq!(named("BACKCORD-1.3.1.exe", "1.3.2"), "BACKCORD-1.3.1.exe");

        // Swapped in under its new name, the old one put aside.
        let program = at("BACKCORD-1.3.1-windows-x64.exe");
        std::fs::write(&program, b"old program").unwrap();
        let new = at(super::NEW_PROGRAM);
        std::fs::write(&new, b"new program").unwrap();
        let named = super::versioned_name(&program, "1.3.2");
        super::swap_in(&new, &program, &named).unwrap();
        assert_eq!(std::fs::read(&named).unwrap(), b"new program");
        assert!(!program.exists() && !new.exists());
        assert_eq!(
            std::fs::read(program.with_file_name(super::OLD_PROGRAM)).unwrap(),
            b"old program"
        );
    }

    #[test]
    fn a_portable_update_unpacks_the_zips_program_and_swaps_it_in() {
        use std::io::Write as _;
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("BACKCORD-windows-x64.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        // Laid out as scripts/package-windows.py makes it: all in one folder.
        zip.start_file("BACKCORD-0.4.1-windows-x64/LICENSE.txt", options)
            .unwrap();
        zip.write_all(b"license").unwrap();
        zip.start_file("BACKCORD-0.4.1-windows-x64/backcord.exe", options)
            .unwrap();
        zip.write_all(b"new program").unwrap();
        zip.finish().unwrap();
        let program = folder.path().join("BACKCORD.exe");
        std::fs::write(&program, b"old program").unwrap();
        let new = program.with_file_name(super::NEW_PROGRAM);
        let unpack = |archive: &Path, to: &Path| {
            super::unpack_program(&std::fs::File::open(archive).unwrap(), to)
        };
        unpack(&archive, &new).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"new program");
        super::swap_in(&new, &program, &program).unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
        assert_eq!(
            std::fs::read(program.with_file_name(super::OLD_PROGRAM)).unwrap(),
            b"old program"
        );
        assert!(!new.exists());
        // A program at the top is found too, but not one further down.
        let flat = folder.path().join("flat.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&flat).unwrap());
        zip.start_file("BACKCORD.exe", options).unwrap();
        zip.write_all(b"flat program").unwrap();
        zip.finish().unwrap();
        unpack(&flat, &new).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"flat program");
        let deep = folder.path().join("deep.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&deep).unwrap());
        zip.start_file("a/b/BACKCORD.exe", options).unwrap();
        zip.finish().unwrap();
        assert!(unpack(&deep, &new).is_err());
        // A ZIP without the program is turned down.
        let empty = folder.path().join("empty.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&empty).unwrap());
        zip.start_file("README.txt", options).unwrap();
        zip.finish().unwrap();
        assert!(unpack(&empty, &new).is_err());
    }

    use super::*;
    use crate::update::Version;
    use backcord_core::runtime::BackgroundRuntime;

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.into(),
            url: format!("https://example.test/{name}"),
            size: 1,
        }
    }

    fn release() -> Release {
        Release {
            version: Version::parse("0.4.1").unwrap(),
            tag: "v0.4.1".into(),
            page: String::new(),
            notes: String::new(),
            assets: vec![
                asset("BACKCORD-0.4.1-x86_64.AppImage"),
                asset("BACKCORD-0.4.1-x86_64.AppImage.zsync"),
                asset("BACKCORD-0.4.1-windows-x64-setup.exe"),
                asset("BACKCORD-0.4.1-windows-x64.zip"),
                asset("SHA256SUMS.txt"),
                asset("SHA256SUMS.txt.minisig"),
            ],
        }
    }

    #[test]
    fn only_the_installs_that_own_their_files_are_updated() {
        let folder = tempfile::tempdir().unwrap();
        let app = folder.path().join("BACKCORD.AppImage");
        let program = folder.path().join("backcord.exe");
        let release = release();
        let reason = |source| {
            target_for(&release, source, &program, Some(&app), "").expect_err("not updated here")
        };
        assert!(reason(Source::Manager("Scoop")).contains("Scoop"));
        if cfg!(all(windows, target_arch = "x86_64")) {
            // A portable copy on Windows updates from the release's ZIP.
            let target = target_for(&release, Source::Other, &program, None, "").unwrap();
            assert_eq!(target.asset().name, "BACKCORD-0.4.1-windows-x64.zip");
        } else {
            assert!(reason(Source::Other).contains("can't update itself"));
        }
        if !cfg!(target_arch = "x86_64") {
            return;
        }
        // An AppImage in a folder that can be written to.
        let target = target_for(&release, Source::AppImage, &program, Some(&app), "").unwrap();
        assert_eq!(target.asset().name, "BACKCORD-0.4.1-x86_64.AppImage");
        let (first, second) = (Progress::default(), Progress::default());
        let part = target.part(&first);
        assert_eq!(part.parent(), Some(folder.path()));
        let name = part.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".backcord-update-") && name.ends_with(".part"));
        // Each attempt downloads to a file of its own.
        assert_ne!(target.part(&second), part);
        assert_eq!(target.part(&first), part);
        assert!(
            target_for(&release, Source::AppImage, &program, None, "")
                .unwrap_err()
                .contains("path")
        );
        // An installed program needs the installer's uninstaller beside it;
        // on Windows, without one it updates from the ZIP.
        if cfg!(windows) {
            let target = target_for(&release, Source::Installer, &program, None, "").unwrap();
            assert_eq!(target.asset().name, "BACKCORD-0.4.1-windows-x64.zip");
        } else {
            assert!(
                reason(Source::Installer).contains("can't update itself"),
                "no uninstaller"
            );
        }
        std::fs::write(folder.path().join("unins000.exe"), b"").unwrap();
        let target = target_for(&release, Source::Installer, &program, None, "").unwrap();
        assert_eq!(target.asset().name, "BACKCORD-0.4.1-windows-x64-setup.exe");
        let part = target.part(&Progress::default());
        assert!(part.parent().unwrap().ends_with("backcord-update"));
        let name = part.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("BACKCORD-0.4.1-windows-x64-setup.exe.") && name.ends_with(".part"),
            "{name}"
        );
    }

    #[test]
    fn a_cancel_stops_an_update_only_before_it_is_tried() {
        let progress = Progress::default();
        progress.stage(Stage::Downloading).unwrap();
        assert!(progress.cancel());
        // The step after the download never begins once cancelled.
        assert!(progress.stage(Stage::Testing).is_err());
        assert!(progress.stage(Stage::Installing).is_err());

        let progress = Progress::default();
        progress.stage(Stage::Testing).unwrap();
        assert!(!progress.cancel(), "being tried, it goes on");
        progress.stage(Stage::Installing).unwrap();
        assert_eq!(progress.read().0, Stage::Installing);
    }

    #[test]
    fn each_flavour_installs_its_own_file_whatever_the_order() {
        let folder = tempfile::tempdir().unwrap();
        let app = folder.path().join("BACKCORD.AppImage");
        let program = folder.path().join("backcord.exe");
        std::fs::write(folder.path().join("unins000.exe"), b"").unwrap();
        if !cfg!(target_arch = "x86_64") {
            return;
        }
        let names = [
            "BACKCORD-0.4.1-full-preview-x86_64.AppImage",
            "BACKCORD-0.4.1-x86_64.AppImage",
            "BACKCORD-0.4.1-full-preview-windows-x64-setup.exe",
            "BACKCORD-0.4.1-windows-x64-setup.exe",
            "SHA256SUMS.txt",
            "SHA256SUMS.txt.minisig",
        ];
        for reversed in [false, true] {
            let mut release = release();
            release.assets = names.iter().map(|name| asset(name)).collect();
            if reversed {
                release.assets.reverse();
            }
            let file = |source, flavour| {
                target_for(&release, source, &program, Some(&app), flavour)
                    .map(|target| target.asset().name.clone())
            };
            assert_eq!(
                file(Source::AppImage, "").unwrap(),
                "BACKCORD-0.4.1-x86_64.AppImage"
            );
            assert_eq!(
                file(Source::AppImage, "-full-preview").unwrap(),
                "BACKCORD-0.4.1-full-preview-x86_64.AppImage"
            );
            assert_eq!(
                file(Source::Installer, "").unwrap(),
                "BACKCORD-0.4.1-windows-x64-setup.exe"
            );
            assert_eq!(
                file(Source::Installer, "-full-preview").unwrap(),
                "BACKCORD-0.4.1-full-preview-windows-x64-setup.exe"
            );
        }
        // The release alone, as every release before the previews.
        let release = release();
        assert!(
            target_for(
                &release,
                Source::AppImage,
                &program,
                Some(&app),
                "-full-preview"
            )
            .is_err(),
            "the preview never takes the release's AppImage"
        );
    }

    #[test]
    fn a_release_without_its_file_sums_or_signature_is_not_installed() {
        let folder = tempfile::tempdir().unwrap();
        let app = folder.path().join("BACKCORD.AppImage");
        let program = folder.path().join("backcord.exe");
        std::fs::write(folder.path().join("unins000.exe"), b"").unwrap();
        if !cfg!(target_arch = "x86_64") {
            return;
        }
        let mut release = release();
        release
            .assets
            .retain(|asset| !asset.name.ends_with("-setup.exe"));
        if cfg!(windows) {
            // Without an installer, the ZIP updates it.
            let target = target_for(&release, Source::Installer, &program, None, "").unwrap();
            assert!(target.asset().name.ends_with("-windows-x64.zip"));
        } else {
            assert!(
                target_for(&release, Source::Installer, &program, None, "")
                    .unwrap_err()
                    .contains("no Windows installer")
            );
        }
        release
            .assets
            .retain(|asset| asset.name != "SHA256SUMS.txt.minisig");
        assert!(
            target_for(&release, Source::AppImage, &program, Some(&app), "")
                .unwrap_err()
                .contains("isn't signed")
        );
        release
            .assets
            .retain(|asset| asset.name != "SHA256SUMS.txt");
        assert!(
            target_for(&release, Source::AppImage, &program, Some(&app), "")
                .unwrap_err()
                .contains("SHA256SUMS")
        );
    }

    #[test]
    fn what_an_update_cut_off_halfway_left_goes_once_it_is_old() {
        let downloads = tempfile::tempdir().unwrap();
        let program = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        let made = |folder: &Path, name: &str, age: std::time::Duration| {
            let path = folder.join(name);
            let file = std::fs::File::create(&path).unwrap();
            file.set_modified(now - age).unwrap();
            path
        };
        let long = LEFT_FOR * 2;
        let short = LEFT_FOR / 2;
        let gone = [
            made(
                downloads.path(),
                "BACKCORD-0.4.1-windows-x64.zip.7-0.part",
                long,
            ),
            made(
                downloads.path(),
                "BACKCORD-0.4.1-windows-x64-setup.exe",
                long,
            ),
            made(
                downloads.path(),
                "BACKCORD-0.4.1-windows-x64-setup.log",
                long,
            ),
            made(program.path(), NEW_PROGRAM, long),
            made(program.path(), ".backcord-update-7-0.exe", long),
            made(program.path(), ".backcord-update-7-0.part", long),
        ];
        let kept = [
            // One that may still wait for a call to end.
            made(
                downloads.path(),
                "BACKCORD-0.4.2-windows-x64-setup.exe",
                short,
            ),
            // Neither is an update's.
            made(downloads.path(), "notes.log", long),
            made(program.path(), "BACKCORD.exe", long),
            // Another window's, ready.
            made(program.path(), ".backcord-update-8-0.exe", short),
        ];
        remove_leftovers(downloads.path(), program.path(), now);
        assert!(gone.iter().all(|path| !path.exists()));
        assert!(kept.iter().all(|path| path.exists()));
        // Neither folder there: nothing to do.
        remove_leftovers(&downloads.path().join("none"), &kept[0], now);
        assert!(kept[0].exists());
    }

    #[test]
    fn sums_are_read_as_sha256sum_writes_them() {
        let hash = "a".repeat(64);
        let text = format!(
            "{hash}  BACKCORD-1.AppImage\n{hash} *binary.exe\nnot a sum line\n{} short\n{} nothex.bin\n",
            "b".repeat(8),
            "z".repeat(64),
        );
        let sums = parse_sums(&text);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums["BACKCORD-1.AppImage"], hash);
        assert_eq!(sums["binary.exe"], hash);
    }

    #[test]
    fn the_windows_command_quotes_every_path_and_refuses_odd_ones() {
        let line = windows_command(
            Path::new(r"C:\Temp\backcord-update\Setup.exe"),
            Some(Path::new(
                r"C:\Users\Jörg Müller\AppData\Local\Programs\BACKCORD\backcord.exe",
            )),
            &[],
            Path::new(r"C:\Temp\backcord-update\Setup.log"),
        )
        .unwrap();
        assert_eq!(
            line,
            "start \"\" /wait \"C:\\Temp\\backcord-update\\Setup.exe\" /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /LOG=\"C:\\Temp\\backcord-update\\Setup.log\" & start \"\" \"C:\\Users\\Jörg Müller\\AppData\\Local\\Programs\\BACKCORD\\backcord.exe\" & del /q \"C:\\Temp\\backcord-update\\Setup.exe\""
        );
        for odd in [r"C:\100%\backcord.exe", "C:\\a\"b\\backcord.exe"] {
            assert_eq!(
                windows_command(
                    Path::new("s.exe"),
                    Some(Path::new(odd)),
                    &[],
                    Path::new("s.log")
                ),
                None
            );
        }
        // As BACKCORD quits, nothing starts after it.
        assert_eq!(
            windows_command(
                Path::new("s.exe"),
                None,
                &["--x".into()],
                Path::new("s.log")
            )
            .unwrap(),
            "start \"\" /wait \"s.exe\" /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /LOG=\"s.log\" & del /q \"s.exe\""
        );
        // The arguments the program had come back with it, quoted the same way.
        let line = windows_command(
            Path::new("s.exe"),
            Some(Path::new("y.exe")),
            &["--data-dir".into(), r"D:\My data".into()],
            Path::new("s.log"),
        )
        .unwrap();
        assert!(
            line.contains(r#"start "" "y.exe" "--data-dir" "D:\My data" & del"#),
            "{line}"
        );
        // A drive's root ends in a backslash, which mustn't escape the quote.
        let line = windows_command(
            Path::new("s.exe"),
            Some(Path::new("y.exe")),
            &["--data-dir".into(), r"D:\".into()],
            Path::new("s.log"),
        )
        .unwrap();
        assert!(line.contains(r#""--data-dir" "D:\\" & del"#), "{line}");
        assert_eq!(
            windows_command(
                Path::new("s.exe"),
                Some(Path::new("y.exe")),
                &["100%".into()],
                Path::new("s.log")
            ),
            None
        );
    }

    /// A small HTTP server on this computer that answers each request from `files`.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut request = [0u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]);
                let path = request
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_owned();
                match files.iter().find(|(name, _)| *name == path) {
                    Some((_, body)) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(body);
                    }
                    None => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
            }
        });
        format!("http://{address}")
    }

    /// The installer's download folder is shared, so the tests that use it
    /// take turns.
    static INSTALLER_FOLDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn client() -> reqwest::Client {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        reqwest::Client::new()
    }

    fn sha(bytes: &[u8]) -> String {
        super::hex(&Sha256::digest(bytes))
    }

    /// `testdata/NAME.minisig`, which `testdata/sign` made for what a test
    /// serves as the sums.
    fn signed(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/update/testdata")
            .join(format!("{name}.minisig"));
        std::fs::read(path).unwrap()
    }

    /// A signature that is good, but the nightly key's on a stable release, or
    /// that isn't there, stops the update before the download.
    #[test]
    fn a_release_without_its_own_signature_is_not_downloaded() {
        let _turn = INSTALLER_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
        let runtime = BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let new = b"#!/bin/sh\nexit 0\n".to_vec();
            let name = "BACKCORD-0.4.1-windows-x64-setup.exe";
            let sums = format!("{}  {name}\n", sha(&new)).into_bytes();
            for (signature, error) in [
                (Some(b"".to_vec()), "doesn't check out"),
                (Some(signed("nightly-as-stable")), "doesn't check out"),
                (None, "GitHub is having problems"),
            ] {
                let mut files = vec![(name, new.clone()), ("SHA256SUMS.txt", sums.clone())];
                files.extend(signature.map(|body| ("SHA256SUMS.txt.minisig", body)));
                let release = served_release(&serve(files));
                let folder = tempfile::tempdir().unwrap();
                let target = Target::Installer {
                    asset: release
                        .assets
                        .iter()
                        .find(|asset| asset.name == name)
                        .unwrap()
                        .clone(),
                    program: folder.path().join("backcord.exe"),
                };
                let progress = Arc::new(Progress::default());
                let result = prepare(&runtime, &client(), &release, &target, progress.clone())
                    .await
                    .unwrap_err();
                assert!(result.contains(error), "{result}");
                assert_eq!(progress.read().0, Stage::Starting, "nothing was downloaded");
                assert!(!target.part(&progress).exists());
            }
        });
    }

    /// A release whose AppImage and sums are served from `base`.
    fn served_release(base: &str) -> Release {
        let mut release = release();
        for asset in &mut release.assets {
            asset.url = format!("{base}/{}", asset.name);
        }
        release
    }

    #[test]
    fn a_download_that_matches_its_sum_is_installed() {
        let _turn = INSTALLER_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
        let runtime = BackgroundRuntime::new().unwrap();
        runtime.block_on(matching_download(&runtime));
    }

    async fn matching_download(runtime: &BackgroundRuntime) {
        let new = b"#!/bin/sh\nexit 0\n".to_vec();
        let name = "BACKCORD-0.4.1-windows-x64-setup.exe";
        let sums = format!("{}  {name}\n", sha(&new)).into_bytes();
        let base = serve(vec![
            ("BACKCORD-0.4.1-windows-x64-setup.exe", new.clone()),
            ("SHA256SUMS.txt", sums),
            ("SHA256SUMS.txt.minisig", signed("installer")),
        ]);
        let release = served_release(&base);
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("backcord.exe");
        let target = Target::Installer {
            asset: release
                .assets
                .iter()
                .find(|asset| asset.name == name)
                .unwrap()
                .clone(),
            program: program.clone(),
        };
        let progress = Arc::new(Progress::default());
        let prepared = prepare(runtime, &client(), &release, &target, progress.clone())
            .await
            .unwrap();
        let Prepared::Installer { installer, .. } = prepared else {
            panic!("an installer was expected");
        };
        assert_eq!(std::fs::read(&installer).unwrap(), new);
        let (stage, fraction) = progress.read();
        assert_eq!(stage, Stage::Installing);
        assert_eq!(fraction, Some(1.0));
        let _ = std::fs::remove_dir_all(installer.parent().unwrap());
    }

    #[test]
    fn a_download_that_does_not_match_leaves_nothing_behind() {
        let _turn = INSTALLER_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
        let runtime = BackgroundRuntime::new().unwrap();
        runtime.block_on(mismatched_download(&runtime));
    }

    async fn mismatched_download(runtime: &BackgroundRuntime) {
        let name = "BACKCORD-0.4.1-windows-x64-setup.exe";
        let sums = format!("{}  {name}\n", sha(b"what was published")).into_bytes();
        let base = serve(vec![
            (
                "BACKCORD-0.4.1-windows-x64-setup.exe",
                b"something else".to_vec(),
            ),
            ("SHA256SUMS.txt", sums),
            ("SHA256SUMS.txt.minisig", signed("mismatched")),
        ]);
        let release = served_release(&base);
        let folder = tempfile::tempdir().unwrap();
        let target = Target::Installer {
            asset: release
                .assets
                .iter()
                .find(|a| a.name == name)
                .unwrap()
                .clone(),
            program: folder.path().join("backcord.exe"),
        };
        let progress = Arc::new(Progress::default());
        let error = prepare(runtime, &client(), &release, &target, progress.clone())
            .await
            .unwrap_err();
        assert!(error.contains("doesn't match"), "{error}");
        assert!(!target.part(&progress).exists());
        // A release that publishes no sum for the file isn't trusted either.
        let base = serve(vec![
            ("BACKCORD-0.4.1-windows-x64-setup.exe", b"x".to_vec()),
            ("SHA256SUMS.txt", b"".to_vec()),
            ("SHA256SUMS.txt.minisig", signed("empty")),
        ]);
        let release = served_release(&base);
        let error = prepare(
            runtime,
            &client(),
            &release,
            &target,
            Arc::new(Progress::default()),
        )
        .await
        .unwrap_err();
        assert!(error.contains("couldn't be verified"), "{error}");
    }

    #[test]
    fn a_release_offers_its_packed_program_only_to_its_own_flavour() {
        let mut release = release();
        assert_eq!(packed_of(&release, ""), None);
        for name in [
            "BACKCORD-0.4.1-full-preview-windows-x64.update",
            "BACKCORD-0.4.1-windows-x64.update",
        ] {
            release.assets.insert(0, asset(name));
        }
        let name = |flavour| packed_of(&release, flavour).unwrap().name.clone();
        assert_eq!(name(""), "BACKCORD-0.4.1-windows-x64.update");
        assert_eq!(
            name("-full-preview"),
            "BACKCORD-0.4.1-full-preview-windows-x64.update"
        );
        // Versions that don't know it look for these ends, and find the ZIP.
        for end in ["-windows-x64.zip", "-windows-x64-setup.exe"] {
            assert!(!of_flavour("BACKCORD-0.4.1-windows-x64.update", end, ""));
        }
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("backcord.exe");
        let Target::Portable { asset, zip, .. } =
            target_for(&release, Source::Other, &program, None, "").unwrap()
        else {
            panic!("a portable copy was expected");
        };
        assert_eq!(asset.name, "BACKCORD-0.4.1-windows-x64.update");
        assert_eq!(zip.unwrap().name, "BACKCORD-0.4.1-windows-x64.zip");
    }

    const PACKED: &str = "BACKCORD-0.4.1-windows-x64.update";
    const ZIP: &str = "BACKCORD-0.4.1-windows-x64.zip";

    /// Updates a portable copy from a release that serves `files` and signed
    /// `sums`: what the new program holds, or why there's none.
    fn portable_update(
        files: Vec<(&'static str, Vec<u8>)>,
        sums: &[(&str, String)],
        progress: &Progress,
        try_out: fn(&Path) -> Result<Tried, String>,
    ) -> Result<Vec<u8>, String> {
        let _turn = INSTALLER_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
        let release = release();
        let base = serve(files);
        let served = |name: &str| Asset {
            url: format!("{base}/{name}"),
            ..asset(name)
        };
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("BACKCORD.exe");
        std::fs::write(&program, b"old program").unwrap();
        let target = Target::Portable {
            asset: served(PACKED),
            zip: Some(served(ZIP)),
            program: program.clone(),
        };
        let sums: HashMap<String, String> = sums
            .iter()
            .map(|(name, sum)| ((*name).to_owned(), sum.clone()))
            .collect();
        let part = target.part(progress);
        let runtime = BackgroundRuntime::new().unwrap();
        let client = client();
        let attempt = Attempt {
            runtime: &runtime,
            client: &client,
            release: &release,
            part: &part,
            progress,
            try_out,
        };
        let result = runtime.block_on(attempt.bring(&target, &sums));
        let _ = std::fs::remove_file(&part);
        assert_eq!(std::fs::read(&program).unwrap(), b"old program");
        // Named for the attempt: another window's can't be half written there.
        let new = program.with_file_name(format!(".backcord-update-{}.exe", progress.id()));
        match result {
            Ok(prepared) => {
                assert_eq!(
                    prepared,
                    Prepared::Portable {
                        new: new.clone(),
                        program: program.clone(),
                        named: program,
                    }
                );
                Ok(std::fs::read(new).unwrap())
            }
            Err(why) => {
                assert!(!new.exists(), "nothing half unpacked stays");
                Err(why)
            }
        }
    }

    /// A release's ZIP with `program` in it.
    fn zip_of(program: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("BACKCORD-0.4.1-windows-x64/backcord.exe", options)
            .unwrap();
        zip.write_all(program).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_portable_copy_takes_the_packed_program_and_falls_back_to_the_zip() {
        let packed = crate::update::packed::pack(b"from the packed file", 20, true);
        let zip = zip_of(b"from the ZIP");
        let odd = b"signed, but not an update".to_vec();
        let both = [(PACKED, sha(&packed)), (ZIP, sha(&zip))];
        let update = |files, sums: &[(&str, String)]| {
            portable_update(files, sums, &Progress::default(), |_| Ok(Tried::Passed))
        };
        // The packed one alone is enough: the ZIP isn't asked for.
        assert_eq!(
            update(vec![(PACKED, packed.clone())], &both).unwrap(),
            b"from the packed file"
        );
        let to_the_zip = [
            ("not there", vec![(ZIP, zip.clone())], both.to_vec()),
            (
                "not the file signed",
                vec![(PACKED, odd.clone()), (ZIP, zip.clone())],
                both.to_vec(),
            ),
            (
                "not among the signed sums",
                vec![(PACKED, packed), (ZIP, zip.clone())],
                vec![(ZIP, sha(&zip))],
            ),
            (
                "signed, but it doesn't unpack",
                vec![(PACKED, odd.clone()), (ZIP, zip.clone())],
                vec![(PACKED, sha(&odd)), (ZIP, sha(&zip))],
            ),
        ];
        for (why, files, sums) in to_the_zip {
            assert_eq!(update(files, &sums).unwrap(), b"from the ZIP", "{why}");
        }
        // The ZIP it falls back to is checked as strictly.
        let error = update(vec![(PACKED, odd), (ZIP, zip_of(b"another"))], &both).unwrap_err();
        assert!(error.contains("doesn't match"), "{error}");
        let error = update(vec![(ZIP, zip)], &[]).unwrap_err();
        assert!(error.contains("couldn't be verified"), "{error}");
    }

    /// The program is tried before anything is swapped: one that doesn't run
    /// here is dropped, and the ZIP, which holds the same, isn't fetched.
    #[test]
    fn a_portable_program_that_fails_its_check_is_never_put_in_place() {
        let packed = crate::update::packed::pack(b"from the packed file", 20, true);
        let zip = zip_of(b"from the ZIP");
        let sums = [(PACKED, sha(&packed)), (ZIP, sha(&zip))];
        let error = portable_update(
            vec![(PACKED, packed), (ZIP, zip)],
            &sums,
            &Progress::default(),
            |new| {
                assert_eq!(std::fs::read(new).unwrap(), b"from the packed file");
                Err("it doesn't run here".into())
            },
        )
        .unwrap_err();
        assert_eq!(error, "it doesn't run here");
    }

    /// A check that ran out of time says nothing against the program, so the
    /// update is made ready all the same.
    #[test]
    fn a_portable_program_whose_check_runs_out_of_time_is_still_made_ready() {
        let packed = crate::update::packed::pack(b"from the packed file", 20, true);
        let sums = [(PACKED, sha(&packed))];
        portable_update(vec![(PACKED, packed)], &sums, &Progress::default(), |new| {
            assert_eq!(std::fs::read(new).unwrap(), b"from the packed file");
            Ok(Tried::OutOfTime)
        })
        .unwrap();
    }

    /// Passing, failing and running out of time are three answers, asked of
    /// programs of the system's.
    #[test]
    fn a_check_out_of_time_is_told_from_one_that_failed() {
        use std::time::{Duration, Instant};
        let start = |program: &str, arguments: &[&str]| {
            std::process::Command::new(backcord_core::system_program::system(program))
                .args(arguments)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        #[cfg(windows)]
        let (mut passes, mut fails, mut hangs) = (
            start("cmd.exe", &["/C", "exit 0"]),
            start("cmd.exe", &["/C", "exit 3"]),
            start("ping.exe", &["-n", "60", "127.0.0.1"]),
        );
        #[cfg(not(windows))]
        let (mut passes, mut fails, mut hangs) = (
            start("sh", &["-c", "exit 0"]),
            start("sh", &["-c", "exit 3"]),
            start("sleep", &["60"]),
        );
        let long = Duration::from_secs(50);
        assert_eq!(wait_for_check(&mut passes, long), Ok(Tried::Passed));
        assert_eq!(
            wait_for_check(&mut fails, long),
            Err("The new version didn't pass its start-up check.".to_owned())
        );
        let started = Instant::now();
        assert_eq!(
            wait_for_check(&mut hangs, Duration::from_millis(200)),
            Ok(Tried::OutOfTime)
        );
        assert!(started.elapsed() < long, "it was stopped, not waited out");
        assert!(hangs.try_wait().unwrap().is_some(), "it no longer runs");
    }

    /// A folder with a program and the one that's to take its place.
    fn waiting() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("BACKCORD-0.4.0.exe");
        let new = folder.path().join(".backcord-update-1-0.exe");
        std::fs::write(&program, b"old program").unwrap();
        std::fs::write(&new, b"new program").unwrap();
        (folder, program, new)
    }

    #[test]
    fn a_new_program_that_does_not_start_gives_its_place_back() {
        // Under the old one's name, and under one of its own.
        for own_name in [false, true] {
            let (_folder, program, new) = waiting();
            let named = if own_name {
                program.with_file_name("BACKCORD-0.4.1.exe")
            } else {
                program.clone()
            };
            let blocked = put_in_place(&new, &program, &named, |started| {
                assert_eq!(std::fs::read(started).unwrap(), b"new program");
                Err(std::io::Error::other("blocked"))
            })
            .unwrap_err();
            assert_eq!(blocked.old, program);
            assert!(blocked.why.contains("blocked"), "{}", blocked.why);
            assert_eq!(std::fs::read(&program).unwrap(), b"old program");
            assert!(!new.exists() && (named == program || !named.exists()));
            assert!(!program.with_file_name(OLD_PROGRAM).exists());
        }
        // Taken by an antivirus as it starts: the same.
        let (_folder, program, new) = waiting();
        let taken = put_in_place(&new, &program, &program, |started| {
            std::fs::remove_file(started)?;
            Err(std::io::ErrorKind::NotFound.into())
        });
        assert_eq!(taken.unwrap_err().old, program);
        assert_eq!(std::fs::read(&program).unwrap(), b"old program");
        // Gone before the swap: the old one stays, and nothing is started.
        let (_folder, program, new) = waiting();
        std::fs::remove_file(&new).unwrap();
        let gone = put_in_place(&new, &program, &program, |_| panic!("nothing to start"));
        assert_eq!(gone.unwrap_err().old, program);
        assert_eq!(std::fs::read(&program).unwrap(), b"old program");
    }

    /// Neither the new program nor the old one can take the name: the error
    /// says where the old one lies, and the new one isn't thrown away.
    #[test]
    fn an_old_program_that_cannot_be_put_back_is_named_where_it_lies() {
        // Only moving aside works.
        let aside_alone: Rename = |from, to| {
            if to.ends_with(OLD_PROGRAM) {
                std::fs::rename(from, to)
            } else {
                Err(std::io::Error::other("held"))
            }
        };
        for own_name in [false, true] {
            let (_folder, program, new) = waiting();
            let named = if own_name {
                program.with_file_name("BACKCORD-0.4.1.exe")
            } else {
                program.clone()
            };
            let stuck = put_in_place_by(aside_alone, &new, &program, &named, |_| {
                panic!("nothing to start")
            })
            .unwrap_err();
            assert_eq!(stuck.old, program.with_file_name(OLD_PROGRAM));
            assert_eq!(std::fs::read(&stuck.old).unwrap(), b"old program");
            assert!(stuck.why.contains("isn't back"), "{}", stuck.why);
            assert_eq!(std::fs::read(&new).unwrap(), b"new program");
            assert!(!program.exists() && !named.exists());
        }
    }

    /// The old program stays or comes back under its name, so the new one
    /// that couldn't go in is removed.
    #[test]
    fn a_new_program_that_cannot_go_in_is_removed_once_the_old_one_is_back() {
        let nothing_moves: Rename = |_, _| Err(std::io::Error::other("held"));
        let not_the_new: Rename = |from, to| {
            if from.ends_with(".backcord-update-1-0.exe") {
                Err(std::io::Error::other("held"))
            } else {
                std::fs::rename(from, to)
            }
        };
        for rename in [nothing_moves, not_the_new] {
            let (_folder, program, new) = waiting();
            let kept = swap_in_by(rename, &new, &program, &program).unwrap_err();
            assert_eq!(kept.old, program);
            assert!(kept.why.contains("held"), "{}", kept.why);
            assert_eq!(std::fs::read(&program).unwrap(), b"old program");
            assert!(!new.exists());
        }
    }

    #[test]
    fn a_new_program_that_starts_stays_in_place() {
        let (_folder, program, new) = waiting();
        assert_eq!(put_in_place(&new, &program, &program, |_| Ok(())), Ok(()));
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
        assert_eq!(
            std::fs::read(program.with_file_name(OLD_PROGRAM)).unwrap(),
            b"old program"
        );
    }

    /// What's unpacked is read from the file that was checked, not from
    /// whatever has its name by then.
    #[test]
    fn a_file_put_in_the_downloads_place_is_not_what_is_unpacked() {
        let folder = tempfile::tempdir().unwrap();
        let (part, to) = (folder.path().join("a.part"), folder.path().join("a.exe"));
        let mut file = open_part(&part).unwrap();
        file.write_all(&zip_of(b"checked")).unwrap();
        #[cfg(windows)]
        assert!(
            File::options().write(true).open(&part).is_err(),
            "nobody writes to it meanwhile"
        );
        std::fs::rename(&part, folder.path().join("moved")).unwrap();
        std::fs::write(&part, zip_of(b"another")).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        unpack_program(&file, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"checked");
    }

    #[test]
    fn an_installer_changed_while_it_waited_does_not_run() {
        let folder = tempfile::tempdir().unwrap();
        let installer = folder.path().join("setup.exe");
        std::fs::write(&installer, b"checked").unwrap();
        let sum = sha(b"checked");
        let held = unchanged(&installer, &sum).unwrap();
        #[cfg(windows)]
        assert!(File::options().write(true).open(&installer).is_err());
        drop(held);
        std::fs::write(&installer, b"changed").unwrap();
        assert!(unchanged(&installer, &sum).is_err());
        assert!(unchanged(&folder.path().join("none"), &sum).is_err());
    }

    #[test]
    fn a_cancelled_or_cut_off_packed_download_does_not_go_on_to_the_zip() {
        let packed = crate::update::packed::pack(b"from the packed file", 20, true);
        let zip = zip_of(b"from the ZIP");
        let sums = [(PACKED, sha(&packed)), (ZIP, sha(&zip))];
        let progress = Progress::default();
        assert!(progress.cancel());
        let files = vec![(PACKED, packed), (ZIP, zip)];
        let error = portable_update(files, &sums, &progress, |_| Ok(Tried::Passed)).unwrap_err();
        assert!(error.contains("cancelled"), "{error}");

        // A server that stops after three bytes of a hundred.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let _asked = stream.read(&mut [0u8; 2048]).unwrap_or(0);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc");
            }
        });
        let folder = tempfile::tempdir().unwrap();
        let runtime = BackgroundRuntime::new().unwrap();
        let (client, to) = (client(), folder.path().join("part"));
        let cut = runtime.block_on(download(&client, &url, &to, 100, &Progress::default()));
        assert!(matches!(cut, Err(Failed::Update(_))), "{cut:?}");
    }

    /// How a server that cuts files off goes on after the first cut.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Goes {
        /// With the part asked for.
        On,
        /// With the whole file: it knows no parts.
        Whole,
        /// With another part than the one asked for, then whole.
        Astray,
        /// It doesn't have the file any more.
        Gone,
    }

    /// Serves `body`, cut off at `cut` the first time: its address, and the
    /// bytes of it sent so far.
    fn cuts_off(body: Vec<u8>, cut: usize, goes: Goes) -> (String, Arc<AtomicU64>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        let sent = Arc::new(AtomicU64::new(0));
        let counted = sent.clone();
        std::thread::spawn(move || {
            let mut asked = 0;
            while let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).to_lowercase();
                let from: Option<usize> = request
                    .split_once("range: bytes=")
                    .and_then(|(_, range)| range.split_once('-'))
                    .and_then(|(from, _)| from.parse().ok());
                asked += 1;
                let all = body.len();
                let (head, part) = match (asked, goes, from) {
                    (1, ..) => (format!("200 OK\r\nContent-Length: {all}"), &body[..cut]),
                    (_, Goes::Gone, _) => ("404 Not Found\r\nContent-Length: 0".into(), &body[..0]),
                    (_, Goes::On, Some(from)) => (
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{all}\r\nContent-Length: {}",
                            all - 1,
                            all - from
                        ),
                        &body[from..],
                    ),
                    (_, Goes::Astray, Some(_)) => (
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes 0-9/{all}\r\nContent-Length: 10"
                        ),
                        &body[..10],
                    ),
                    _ => (format!("200 OK\r\nContent-Length: {all}"), &body[..]),
                };
                let _ = write!(stream, "HTTP/1.1 {head}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(part);
                counted.fetch_add(part.len() as u64, Ordering::Relaxed);
            }
        });
        (url, sent)
    }

    /// A download cut off started from its beginning, by hand: it goes on by
    /// itself, and is the same file however the server goes on.
    #[test]
    fn a_download_cut_off_goes_on_to_the_same_file() {
        let runtime = BackgroundRuntime::new().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let body: Vec<u8> = (0..200_000u32).map(|at| (at % 251) as u8).collect();
        let (all, cut) = (body.len() as u64, 180_000);
        for (goes, most) in [
            (Goes::On, all),
            (Goes::Whole, all + cut),
            (Goes::Astray, all + cut + 10),
        ] {
            let (url, sent) = cuts_off(body.clone(), cut as usize, goes);
            let to = folder.path().join("part");
            let progress = Progress::default();
            let (sum, mut file) = runtime
                .block_on(download(&client(), &url, &to, 1, &progress))
                .unwrap();
            assert_eq!(sum, sha(&body), "{goes:?}");
            let mut written = Vec::new();
            std::io::copy(&mut file, &mut written).unwrap();
            assert!(written == body, "{goes:?}");
            assert_eq!(progress.done.load(Ordering::Relaxed), all, "{goes:?}");
            assert_eq!(progress.total.load(Ordering::Relaxed), all);
            // What it was before is sent once more only where it must be. The
            // server may not have sent all of a part left unread.
            let sent = sent.load(Ordering::Relaxed);
            assert!(sent <= most, "{goes:?}: {sent} bytes");
        }
        // One that's gone meanwhile isn't asked for again and again.
        let (url, _) = cuts_off(body, 10, Goes::Gone);
        let to = folder.path().join("gone");
        let gone = runtime.block_on(download(&client(), &url, &to, 1, &Progress::default()));
        assert!(matches!(gone, Err(Failed::File(_))), "{gone:?}");
    }

    #[test]
    fn only_the_part_asked_for_goes_on_a_download() {
        assert!(follows("bytes 90-99/100", 90, 100));
        assert!(follows("bytes 90-99/*", 90, 100));
        for other in [
            "bytes 0-99/100",
            "bytes 91-99/100",
            "bytes 90-99/101",
            "bytes */100",
            "90-99/100",
            "",
        ] {
            assert!(!follows(other, 90, 100), "{other}");
        }
    }

    /// The sums and their signature are asked for together: this server
    /// answers neither before it was asked for both.
    #[test]
    fn the_sums_and_their_signature_are_fetched_together() {
        let _turn = INSTALLER_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut asked: Vec<_> = (0..2).map(|_| listener.accept().unwrap().0).collect();
            for stream in &mut asked {
                let _request = stream.read(&mut [0u8; 2048]).unwrap_or(0);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc",
                );
            }
        });
        let runtime = BackgroundRuntime::new().unwrap();
        let release = served_release(&base);
        let folder = tempfile::tempdir().unwrap();
        let target = Target::Installer {
            asset: release.assets[0].clone(),
            program: folder.path().join("backcord.exe"),
        };
        let client = client();
        let error = runtime
            .block_on(async {
                let prepared = prepare(&runtime, &client, &release, &target, Arc::default());
                tokio::time::timeout(Duration::from_secs(20), prepared).await
            })
            .expect("both asked for before either is answered")
            .unwrap_err();
        assert!(error.contains("doesn't check out"), "{error}");
        server.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_that_runs_replaces_the_old_one_and_one_that_does_not_is_dropped() {
        let runtime = BackgroundRuntime::new().unwrap();
        runtime.block_on(appimage_download(&runtime));
    }

    #[cfg(unix)]
    async fn appimage_download(runtime: &BackgroundRuntime) {
        use std::os::unix::fs::PermissionsExt;
        if !cfg!(target_arch = "x86_64") {
            return;
        }
        let name = "BACKCORD-0.4.1-x86_64.AppImage";
        let folder = tempfile::tempdir().unwrap();
        let current = folder.path().join("BACKCORD.AppImage");
        std::fs::write(&current, b"old").unwrap();
        for (script, works, signature) in [
            (&b"#!/bin/sh\nexit 0\n"[..], true, "appimage-works"),
            (&b"#!/bin/sh\nexit 3\n"[..], false, "appimage-fails"),
        ] {
            let sums = format!("{}  {name}\n", sha(script)).into_bytes();
            let base = serve(vec![
                ("BACKCORD-0.4.1-x86_64.AppImage", script.to_vec()),
                ("SHA256SUMS.txt", sums),
                ("SHA256SUMS.txt.minisig", signed(signature)),
            ]);
            let release = served_release(&base);
            let target = Target::AppImage {
                asset: release
                    .assets
                    .iter()
                    .find(|a| a.name == name)
                    .unwrap()
                    .clone(),
                current: current.clone(),
            };
            let progress = Arc::new(Progress::default());
            let result = prepare(runtime, &client(), &release, &target, progress.clone()).await;
            assert!(!target.part(&progress).exists());
            if works {
                assert_eq!(result, Ok(Prepared::Replaced(current.clone())));
                assert_eq!(std::fs::read(&current).unwrap(), script);
                assert_eq!(
                    std::fs::metadata(&current).unwrap().permissions().mode() & 0o111,
                    0o111
                );
            } else {
                assert!(result.unwrap_err().contains("start-up check"));
                // The program that works is still there.
                assert_ne!(std::fs::read(&current).unwrap(), script);
            }
        }
    }
}
