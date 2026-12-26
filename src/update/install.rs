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
//!   release that carries the program alone in zstd as well ([`super::packed`])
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
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

use backcord_core::runtime::BackgroundRuntime;
use sha2::{Digest, Sha256};

use super::{Asset, Release, Source, signature};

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
        let attempt = format!("{}-{}", std::process::id(), progress.attempt);
        match self {
            Target::AppImage { current, .. } => {
                current.with_file_name(format!(".backcord-update-{attempt}.part"))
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
        .find(|asset| of_flavour(&asset.name, "-windows-x64.exe.zst", flavour))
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

/// Downloads `url` to `to` a chunk at a time, hashing as it goes; returns the
/// SHA-256 as lower-case hex.
async fn download(
    client: &reqwest::Client,
    url: &str,
    to: &Path,
    expected_size: u64,
    progress: &Progress,
) -> Result<String, Failed> {
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(Failed::asked)?;
    progress.total.store(
        response.content_length().unwrap_or(expected_size),
        Ordering::Relaxed,
    );
    progress.done.store(0, Ordering::Relaxed);
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(Failed::disk)?;
    }
    let mut file = std::fs::File::create(to).map_err(Failed::disk)?;
    let mut hasher = Sha256::new();
    // No release of BACKCORD comes near this: a download that runs on is
    // stopped rather than filling the disk.
    const MOST: u64 = 512 << 20;
    let mut written = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(Failed::asked)? {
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
    Ok(hex(&hasher.finalize()))
}

/// Downloads `asset` to `part` and checks it against `sums`, the release's
/// signed ones.
async fn fetch(
    client: &reqwest::Client,
    sums: &HashMap<String, String>,
    asset: &Asset,
    part: &Path,
    progress: &Progress,
) -> Result<(), Failed> {
    let expected = sums.get(&asset.name).ok_or_else(|| {
        Failed::File(format!(
            "The download of {} couldn't be verified, so it wasn't installed.",
            asset.name
        ))
    })?;
    progress.stage(Stage::Downloading).map_err(Failed::Update)?;
    let actual = download(client, &asset.url, part, asset.size, progress).await?;
    if &actual != expected {
        return Err(Failed::File(format!(
            "{} doesn't match the sum the release published.",
            asset.name
        )));
    }
    Ok(())
}

/// Bytes as lower-case hexadecimal.
fn hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Runs the downloaded AppImage's `--smoke-test` to see that it starts here,
/// giving up after a minute.
#[cfg(unix)]
fn smoke_test(program: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    let mut child = std::process::Command::new(program)
        .arg("--smoke-test")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("The new version wouldn't start: {error}."))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("The new version didn't pass its start-up check.".into()),
            Ok(None) if started.elapsed() > std::time::Duration::from_secs(60) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The new version's start-up check took too long.".into());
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
    Installer {
        installer: PathBuf,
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
    let result = prepare_in(runtime, client, release, target, &part, &progress).await;
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

async fn prepare_in(
    runtime: &BackgroundRuntime,
    client: &reqwest::Client,
    release: &Release,
    target: &Target,
    part: &Path,
    progress: &Arc<Progress>,
) -> Result<Prepared, String> {
    progress.stage(Stage::Starting)?;
    let sums = sums_of(release).ok_or("This release doesn't publish SHA256SUMS.txt.")?;
    let signed = signature_of(release).ok_or(UNSIGNED)?;
    let sums = fetch_small(client, &sums.url, 1 << 20).await?;
    let signed = fetch_small(client, &signed.url, signature::LIMIT).await?;
    signature::verify(&signature::KEYS, sums.as_bytes(), &signed, release)?;
    let sums = parse_sums(&sums);
    bring(runtime, client, release, target, &sums, part, progress).await
}

/// Downloads the release's file to `part`, checks it against `sums`, which
/// are signed, and gets it ready.
async fn bring(
    runtime: &BackgroundRuntime,
    client: &reqwest::Client,
    release: &Release,
    target: &Target,
    sums: &HashMap<String, String>,
    part: &Path,
    progress: &Arc<Progress>,
) -> Result<Prepared, String> {
    let mut asset = target.asset();
    if let Target::Portable {
        zip: Some(zip),
        program,
        ..
    } = target
    {
        let packed = match fetch(client, sums, asset, part, progress).await {
            Ok(()) => unpack_aside(runtime, part, program, progress, super::packed::unpack).await,
            Err(failed) => Err(failed),
        };
        match packed {
            Ok(new) => return portable(new, program, release, progress),
            Err(Failed::Update(why)) => return Err(why),
            Err(Failed::File(why)) => {
                tracing::warn!(%why, "the smaller update can't be used; the ZIP is downloaded");
                // How much of the ZIP is done isn't known until it's asked for.
                progress.total.store(0, Ordering::Relaxed);
                asset = zip;
            }
        }
    }
    fetch(client, sums, asset, part, progress)
        .await
        .map_err(Failed::words)?;
    match target {
        Target::AppImage { current, .. } => {
            // Past this, Cancel does nothing: the rename below is never begun
            // for an update cancelled, nor an update cancelled once it has.
            progress.stage(Stage::Testing)?;
            #[cfg(unix)]
            {
                let (new, to) = (part.to_path_buf(), current.clone());
                runtime
                    .spawn_blocking(move || {
                        smoke_test(&new)?;
                        // The same folder, so the rename is atomic: the old
                        // program is there or the new one, never half of either.
                        std::fs::rename(&new, &to).map_err(|error| error.to_string())
                    })
                    .await
                    .map_err(|_| "The update stopped partway.".to_owned())??;
                progress.stage(Stage::Installing)?;
                Ok(Prepared::Replaced(current.clone()))
            }
            #[cfg(not(unix))]
            {
                let _ = (runtime, current);
                Err("AppImages are for Linux.".into())
            }
        }
        Target::Portable { program, .. } => {
            let new = unpack_aside(runtime, part, program, progress, |archive, new| {
                unpack_program(archive, new).map_err(Failed::File)
            })
            .await
            .map_err(Failed::words)?;
            portable(new, program, release, progress)
        }
        Target::Installer { asset, program } => {
            progress.stage(Stage::Installing)?;
            let installer = part.with_file_name(&asset.name);
            std::fs::rename(part, &installer).map_err(|error| error.to_string())?;
            Ok(Prepared::Installer {
                installer,
                program: program.clone(),
            })
        }
    }
}

/// Unpacks the checked download `part` with `unpack` to where the new program
/// waits beside `program`, which it returns, and removes `part`.
async fn unpack_aside(
    runtime: &BackgroundRuntime,
    part: &Path,
    program: &Path,
    progress: &Progress,
    unpack: fn(&Path, &Path) -> Result<(), Failed>,
) -> Result<PathBuf, Failed> {
    progress.stage(Stage::Testing).map_err(Failed::Update)?;
    let (download, new) = (part.to_path_buf(), program.with_file_name(NEW_PROGRAM));
    runtime
        .spawn_blocking(move || {
            let unpacked = unpack(&download, &new);
            let _ = std::fs::remove_file(&download);
            unpacked.map(|()| new)
        })
        .await
        .map_err(|_| Failed::Update("The update stopped partway.".to_owned()))?
}

/// The portable update whose program waits at `new`, ready to be swapped in.
fn portable(
    new: PathBuf,
    program: &Path,
    release: &Release,
    progress: &Progress,
) -> Result<Prepared, String> {
    progress.stage(Stage::Installing)?;
    Ok(Prepared::Portable {
        new,
        program: program.to_path_buf(),
        named: versioned_name(program, release.tag.trim_start_matches('v')),
    })
}

/// Where a portable update's program waits beside the running one, and
/// where the running one goes aside for it.
const NEW_PROGRAM: &str = ".backcord-update.exe";
const OLD_PROGRAM: &str = ".backcord-old.exe";
/// The most a program in the ZIP, or packed alone, may unpack to.
pub const LARGEST_PROGRAM: u64 = 1 << 30;

/// Unpacks the ZIP's program, `BACKCORD.exe` or else its one program, to
/// `to`: at the top, or in the one folder the release's ZIP keeps all in,
/// `BACKCORD-0.5.0-windows-x64/`.
fn unpack_program(archive: &Path, to: &Path) -> Result<(), String> {
    let unreadable =
        |error: zip::result::ZipError| format!("The update's ZIP can't be read: {error}");
    let file = std::fs::File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(unreadable)?;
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
/// Windows allows, and put back if the new one can't take its place.
pub fn swap_in(new: &Path, program: &Path, named: &Path) -> Result<(), String> {
    let mut old = program.with_file_name(OLD_PROGRAM);
    // An old program that can't be removed (a second BACKCORD still runs
    // from it) is left, and this one moves aside under a name of its own.
    if std::fs::remove_file(&old).is_err() && old.exists() {
        old = program.with_file_name(format!(".backcord-old-{}.exe", std::process::id()));
    }
    std::fs::rename(program, &old)
        .map_err(|error| format!("could not move the old program: {error}"))?;
    if let Err(error) = std::fs::rename(new, named) {
        let _ = std::fs::rename(&old, program);
        return Err(format!("could not put the new program in place: {error}"));
    }
    Ok(())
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

/// Removes the program a portable update put aside, once the old BACKCORD
/// that ran from it has ended: tried for a few seconds, in the background,
/// as what older updates left ([`remove_leftovers`]) is.
pub fn remove_old_program() {
    let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(Path::to_path_buf))
    else {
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
/// and in `folder` the program unpacked but never put in place.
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
    let old = |path: &PathBuf| {
        std::fs::symlink_metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > LEFT_FOR)
    };
    std::fs::read_dir(downloads)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(of_an_update)
        .chain([folder.join(NEW_PROGRAM)])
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

/// Runs the installer once BACKCORD has quit, then starts the program again,
/// when it's given.
/// The caller returns right after, so the files can be replaced.
#[cfg(windows)]
pub fn run_installer(
    installer: &Path,
    program: Option<&Path>,
    arguments: &[String],
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let log = installer.with_extension("log");
    let line = windows_command(installer, program, arguments, &log)
        .ok_or("The update's path has a character the installer can't be started with.")?;
    // `/S` makes `cmd` strip the outer quotes only, leaving the inner ones.
    std::process::Command::new(backcord_core::system_program::system("cmd.exe"))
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
pub fn run_installer(_: &Path, _: Option<&Path>, _: &[String]) -> Result<(), String> {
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
        super::unpack_program(&archive, &new).unwrap();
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
        super::unpack_program(&flat, &new).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"flat program");
        let deep = folder.path().join("deep.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&deep).unwrap());
        zip.start_file("a/b/BACKCORD.exe", options).unwrap();
        zip.finish().unwrap();
        assert!(super::unpack_program(&deep, &new).is_err());
        // A ZIP without the program is turned down.
        let empty = folder.path().join("empty.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&empty).unwrap());
        zip.start_file("README.txt", options).unwrap();
        zip.finish().unwrap();
        assert!(super::unpack_program(&empty, &new).is_err());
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
            "BACKCORD-0.4.1-full-preview-windows-x64.exe.zst",
            "BACKCORD-0.4.1-windows-x64.exe.zst",
        ] {
            release.assets.insert(0, asset(name));
        }
        let name = |flavour| packed_of(&release, flavour).unwrap().name.clone();
        assert_eq!(name(""), "BACKCORD-0.4.1-windows-x64.exe.zst");
        assert_eq!(
            name("-full-preview"),
            "BACKCORD-0.4.1-full-preview-windows-x64.exe.zst"
        );
        // Versions that don't know it look for these ends, and find the ZIP.
        for end in ["-windows-x64.zip", "-windows-x64-setup.exe"] {
            assert!(!of_flavour("BACKCORD-0.4.1-windows-x64.exe.zst", end, ""));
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
        assert_eq!(asset.name, "BACKCORD-0.4.1-windows-x64.exe.zst");
        assert_eq!(zip.unwrap().name, "BACKCORD-0.4.1-windows-x64.zip");
    }

    const PACKED: &str = "BACKCORD-0.4.1-windows-x64.exe.zst";
    const ZIP: &str = "BACKCORD-0.4.1-windows-x64.zip";

    /// Updates a portable copy from a release that serves `files` and signed
    /// `sums`: what the new program holds, or why there's none.
    fn portable_update(
        files: Vec<(&'static str, Vec<u8>)>,
        sums: &[(&str, String)],
        progress: &Arc<Progress>,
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
        let result = runtime.block_on(bring(
            &runtime, &client, &release, &target, &sums, &part, progress,
        ));
        let _ = std::fs::remove_file(&part);
        assert_eq!(std::fs::read(&program).unwrap(), b"old program");
        let new = program.with_file_name(NEW_PROGRAM);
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
        let odd = b"signed, but not zstd".to_vec();
        let both = [(PACKED, sha(&packed)), (ZIP, sha(&zip))];
        let update = |files, sums: &[(&str, String)]| {
            portable_update(files, sums, &Arc::new(Progress::default()))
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

    #[test]
    fn a_cancelled_or_cut_off_packed_download_does_not_go_on_to_the_zip() {
        let packed = crate::update::packed::pack(b"from the packed file", 20, true);
        let zip = zip_of(b"from the ZIP");
        let sums = [(PACKED, sha(&packed)), (ZIP, sha(&zip))];
        let progress = Arc::new(Progress::default());
        assert!(progress.cancel());
        let files = vec![(PACKED, packed), (ZIP, zip)];
        let error = portable_update(files, &sums, &progress).unwrap_err();
        assert!(error.contains("cancelled"), "{error}");

        // A server that stops after three bytes of a hundred.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _asked = stream.read(&mut [0u8; 2048]).unwrap_or(0);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc");
        });
        let folder = tempfile::tempdir().unwrap();
        let runtime = BackgroundRuntime::new().unwrap();
        let (client, to) = (client(), folder.path().join("part"));
        let cut = runtime.block_on(download(&client, &url, &to, 100, &Progress::default()));
        assert!(matches!(cut, Err(Failed::Update(_))), "{cut:?}");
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
