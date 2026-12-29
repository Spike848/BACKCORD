//! Custom plug-ins: Luau scripts in the data folder's `plugins` folder, each
//! a folder with its `plugin.toml` and `main.lua`, which hear Discord's events
//! and act through what BACKCORD hands them, as their permissions allow.
//!
//! Each runs in a Luau sandbox of its own on the plug-in host's thread,
//! with a time limit on each call, a memory limit, and turned off after too
//! many errors. See docs/PLUGINS.md.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

mod allowed;

pub use allowed::More;
use allowed::{Allowed, Grant};
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, Table, Value as LuaValue, Variadic, VmState};
use serde_json::Value;

/// The folder plug-ins are kept in, in the data folder.
pub const FOLDER: &str = "plugins";
/// The plug-in API this BACKCORD offers.
pub const API: u32 = 1;
/// How long one call into a plug-in may run.
const CALL_LIMIT: Duration = Duration::from_millis(250);
/// How much memory a plug-in may hold.
const MEMORY_LIMIT: usize = 64 << 20;
/// Errors within a minute that turn a plug-in off.
const MAX_ERRORS: usize = 10;
/// The console's lines kept.
const CONSOLE_LINES: usize = 400;
/// Messages a plug-in may send in ten seconds.
const SENDS: usize = 5;
/// What a plug-in may ask for (messages, notifications, timers, commands)
/// before BACKCORD has seen to it: it's kept outside its memory limit.
const ASKS: usize = 512;
/// The most characters of a message a plug-in sends: Discord's own most.
const MESSAGE: usize = 4000;
/// The most characters of a console line, and of a notification's text.
pub(crate) const LINE: usize = 2000;
/// A plug-in's timers and commands at once.
const TIMERS: usize = 1000;
const COMMANDS: usize = 200;
/// Notifications kept until the window takes them.
const WAITING_ALERTS: usize = 100;
/// The most `backcord.store` keeps for a plug-in, in bytes.
pub(crate) const STORE: usize = 16 << 20;
/// Tables inside tables `backcord.store` takes.
pub(crate) const STORE_DEPTH: usize = 64;
/// Gateway events waiting for the host; past them, while a plug-in holds
/// it, events are dropped.
const WAITING_EVENTS: usize = 4096;
/// The most a plug-in's ZIP may hold, unpacked, and its files.
const UNPACKED: u64 = 64 << 20;
const ZIP_FILES: usize = 2000;

/// What a plug-in asks to be allowed, in its `plugin.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    /// Messages, reactions, typing and voice changes as they come.
    Read,
    /// Sending messages and reactions.
    Send,
    /// Every Discord gateway event, raw.
    Gateway,
    /// Files, programs and the internet.
    FullAccess,
    /// Reading and writing files in its own folder alone.
    Files,
    /// The internet, only to the sites its `plugin.toml` lists in
    /// `domains`, never this computer or its local network.
    Network,
}

impl Permission {
    fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "read" => Self::Read,
            "send" => Self::Send,
            "gateway" => Self::Gateway,
            "full_access" => Self::FullAccess,
            "files" => Self::Files,
            "network" => Self::Network,
            _ => return None,
        })
    }

    /// As `plugin.toml` writes it.
    fn word(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Send => "send",
            Self::Gateway => "gateway",
            Self::FullAccess => "full_access",
            Self::Files => "files",
            Self::Network => "network",
        }
    }

    /// What it allows, in English for the window to translate.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Read => "Read messages and activity",
            Self::Send => "Send messages and reactions",
            Self::Gateway => "See every Discord event",
            Self::FullAccess => "Full access: files, programs and the internet",
            Self::Files => "Read and write files in its own folder",
            Self::Network => "Internet, only to the sites it lists",
        }
    }
}

/// A plug-in's `plugin.toml`.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub api: u32,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// With `network`: the sites it may reach, as `api.github.com` or
    /// `*.example.com` for those under it.
    #[serde(default)]
    pub domains: Vec<String>,
}

/// A plug-in as the settings list it.
#[derive(Clone, Debug)]
pub struct Plugin {
    /// Its folder's name.
    pub id: String,
    pub manifest: Manifest,
    pub permissions: Vec<Permission>,
    pub enabled: bool,
    pub running: bool,
    /// Why it isn't running, while it's on.
    pub error: Option<String>,
    /// What it asks for that wasn't allowed when it was last turned on: it
    /// stays off until it's turned on again.
    pub asks_more: Option<More>,
    /// Its commands, by name, with what they do.
    pub commands: Vec<(String, String)>,
}

/// What the host is asked.
enum Input {
    Gateway(String, Arc<Value>),
    Command {
        plugin: String,
        name: String,
        args: String,
        guild: String,
        channel: String,
    },
    Rescan,
    Enable(String, bool),
    /// The person allowed a plug-in what it asked for as they turned it on.
    Allow(String, Grant),
    Reload(String),
}

/// What a plug-in asked for during a call, done once it returns.
enum Output {
    Command(String, String),
    Timer(RegistryKey, Duration, bool),
    Send {
        channel: String,
        content: String,
        reply: Option<String>,
    },
    React {
        channel: String,
        message: String,
        emoji: String,
    },
    Notify(String, String),
}

struct Shared {
    root: PathBuf,
    plugins: Vec<Plugin>,
}

static STATE: Mutex<Option<Shared>> = Mutex::new(None);
static INPUT: OnceLock<Mutex<mpsc::Sender<Input>>> = OnceLock::new();
static CONSOLE: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static ALERTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// Wakes the window as some join [`ALERTS`].
static WAKE_ALERTS: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The gateway events a running plug-in hears; "*" for all.
static WANTED: RwLock<Option<HashSet<String>>> = RwLock::new(None);
/// The gateway events the host hasn't taken yet.
static PENDING: AtomicUsize = AtomicUsize::new(0);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ask(input: Input) {
    if let Some(sender) = INPUT.get() {
        let _ = lock(sender).send(input);
    }
}

/// The first `most` characters of `text`.
pub(crate) fn head(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .map_or(text, |(end, _)| &text[..end])
}

/// A line in the plug-ins' console, and BACKCORD's log.
fn say(plugin: &str, line: &str) {
    let line = head(line, LINE);
    tracing::info!(plugin, "{line}");
    let stamp = chrono::Local::now().format("%H:%M:%S");
    let mut console = lock(&CONSOLE);
    console.push_back(format!("{stamp} [{plugin}] {line}"));
    while console.len() > CONSOLE_LINES {
        console.pop_front();
    }
}

/// Starts the plug-in host for the data folder `root`, which runs the plug-ins
/// turned on.
pub fn start(root: PathBuf) {
    if INPUT.get().is_some() {
        return;
    }
    let (sender, inputs) = mpsc::channel();
    if INPUT.set(Mutex::new(sender)).is_err() {
        return;
    }
    *lock(&STATE) = Some(Shared {
        root: root.clone(),
        plugins: Vec::new(),
    });
    backcord_discord::plugin_feed::set(Some(Box::new(|name, data| {
        let wanted = WANTED
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|wanted| wanted.contains("*") || wanted.contains(name));
        if wanted && PENDING.load(Ordering::Relaxed) < WAITING_EVENTS {
            PENDING.fetch_add(1, Ordering::Relaxed);
            let data = backcord_discord::plugin_feed::for_plugins(data);
            ask(Input::Gateway(name.to_owned(), Arc::new(data)));
        }
    })));
    let spawned = std::thread::Builder::new()
        .name("plug-ins".into())
        .spawn(move || Host::new(root).run(&inputs));
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start the plug-in host");
    }
    ask(Input::Rescan);
}

/// The plug-ins in the folder, as last looked.
pub fn list() -> Vec<Plugin> {
    lock(&STATE)
        .as_ref()
        .map(|shared| shared.plugins.clone())
        .unwrap_or_default()
}

/// Whether a plug-in is running, so the window looks for its notifications.
pub fn running() -> bool {
    lock(&STATE)
        .as_ref()
        .is_some_and(|shared| shared.plugins.iter().any(|plugin| plugin.running))
}

/// The plug-ins' folder.
pub fn folder() -> Option<PathBuf> {
    lock(&STATE).as_ref().map(|shared| shared.root.join(FOLDER))
}

/// The console's lines, oldest first.
pub fn console() -> Vec<String> {
    lock(&CONSOLE).iter().cloned().collect()
}

pub fn clear_console() {
    lock(&CONSOLE).clear();
}

/// The notifications plug-ins raised since this was last asked: title and
/// text.
pub fn take_alerts() -> Vec<(String, String)> {
    std::mem::take(&mut *lock(&ALERTS))
}

/// Whether [`take_alerts`] has any to give.
pub fn alerts_waiting() -> bool {
    !lock(&ALERTS).is_empty()
}

/// Keeps a plug-in's notification for the window, and wakes it.
fn keep_alert(title: String, body: String) {
    let mut alerts = lock(&ALERTS);
    if alerts.len() < WAITING_ALERTS {
        alerts.push((title, body));
    }
    drop(alerts);
    WAKE_ALERTS.notify_one();
}

/// Returns once notifications may have come since it was last asked: the
/// window waits on it rather than looking each second.
pub async fn alerts_come() {
    WAKE_ALERTS.notified().await;
}

/// Turns a plug-in on or off. On, it's allowed what its card shows it asks
/// for, and no more: its files may have changed since.
pub fn set_enabled(id: &str, on: bool) {
    let mut allowed = None;
    if let Some(shared) = lock(&STATE).as_mut()
        && let Some(plugin) = shared.plugins.iter_mut().find(|plugin| plugin.id == id)
    {
        plugin.enabled = on;
        if on {
            plugin.asks_more = None;
            allowed = Some(Grant::of(&plugin.permissions, &plugin.manifest.domains));
        }
    }
    if let Some(grant) = allowed {
        ask(Input::Allow(id.to_owned(), grant));
    }
    ask(Input::Enable(id.to_owned(), on));
}

/// Starts a plug-in again from its files.
pub fn reload(id: &str) {
    ask(Input::Reload(id.to_owned()));
}

/// Looks at the folder again.
pub fn rescan() {
    ask(Input::Rescan);
}

/// The names of the running plug-ins' commands, which a chat window hands
/// the main one rather than send as text.
pub fn commands() -> Vec<String> {
    lock(&STATE).as_ref().map_or_else(Vec::new, |shared| {
        shared
            .plugins
            .iter()
            .filter(|plugin| plugin.running)
            .flat_map(|plugin| plugin.commands.iter().map(|(name, _)| name.clone()))
            .collect()
    })
}

/// The plug-in that has this command, if one does.
fn command_owner(name: &str) -> Option<String> {
    lock(&STATE).as_ref().and_then(|shared| {
        shared
            .plugins
            .iter()
            .find(|plugin| plugin.running && plugin.commands.iter().any(|(own, _)| own == name))
            .map(|plugin| plugin.id.clone())
    })
}

/// Runs a plug-in's command written as `/name args` in the room `room`;
/// false when no plug-in has it.
pub fn run_command(text: &str, room: &str) -> bool {
    let Some(written) = text.trim().strip_prefix('/') else {
        return false;
    };
    let (name, args) = written
        .split_once(char::is_whitespace)
        .unwrap_or((written, ""));
    let Some(plugin) = command_owner(name) else {
        return false;
    };
    let (guild, channel) = crate::discord::parse_room(room).unwrap_or(("", ""));
    ask(Input::Command {
        plugin,
        name: name.to_owned(),
        args: args.trim().to_owned(),
        guild: guild.to_owned(),
        channel: channel.to_owned(),
    });
    true
}

/// A folder name from what a plug-in is called.
fn id_from(name: &str) -> String {
    let id: String = name
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' || letter == '_' {
                letter.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    id.trim_matches('-').to_owned()
}

/// Installs a plug-in from its `plugin.toml` (with its folder) or a ZIP of it;
/// off until turned on. Its id.
pub fn install(path: &Path) -> Result<String, String> {
    let plugins = folder().ok_or("The plug-in host hasn't started.")?;
    let id = install_into(&plugins, path)?;
    // One put over another of the same name may ask for more than was
    // allowed: it's off until turned on too. One read where it already is
    // stays as it was.
    let in_place = path
        .canonicalize()
        .ok()
        .zip(plugins.join(&id).canonicalize().ok())
        .is_some_and(|(path, home)| path.starts_with(home));
    if !in_place {
        ask(Input::Enable(id.clone(), false));
    }
    ask(Input::Reload(id.clone()));
    Ok(id)
}

/// Puts a plug-in's folder into `plugins`, for `install`. Its id.
fn install_into(plugins: &Path, path: &Path) -> Result<String, String> {
    let staging = tempfile::tempdir().map_err(|error| error.to_string())?;
    let source = if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        unpack(file, staging.path())?;
        find_manifest(staging.path()).ok_or("The ZIP has no plugin.toml.")?
    } else if path.file_name().is_some_and(|name| name == "plugin.toml") {
        path.parent().ok_or("No folder.")?.to_owned()
    } else if path.is_dir() {
        path.to_owned()
    } else {
        return Err("Choose a plug-in's plugin.toml or a ZIP of its folder.".into());
    };
    let manifest = read_manifest(&source)?;
    if !source.join("main.lua").is_file() {
        return Err("The plug-in has no main.lua.".into());
    }
    let named = if manifest.name.is_empty() {
        source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        manifest.name
    };
    let id = id_from(&named);
    if id.is_empty() {
        return Err("The plug-in has no name.".into());
    }
    let target = plugins.join(&id);
    // A plugin.toml chosen inside its own installed folder is already in
    // place: removing the target would delete the source.
    if target.exists() && std::fs::canonicalize(&source).ok() == std::fs::canonicalize(&target).ok()
    {
        return Ok(id);
    }
    put_in_place(plugins, &source, &target).map_err(|error| error.to_string())?;
    Ok(id)
}

/// A path written in a ZIP as plain names joined by `/`; none when it leads
/// out of the folder, or when Windows would read it as another file's
/// (`main.lua.`, `main.lua::$DATA`).
fn plain_path(written: &str) -> Option<String> {
    let written = written.replace('\\', "/");
    let mut parts = Vec::new();
    for part in written.trim_end_matches('/').split('/') {
        if part == "." {
            continue;
        }
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(|letter: char| letter == ':' || letter.is_control())
        {
            return None;
        }
        parts.push(part);
    }
    Some(parts.join("/"))
}

/// The files in a plug-in's ZIP, in its order, as `plain_path` writes them,
/// folders ending in `/`. A ZIP with links or odd names is refused: what
/// it installs must be what its preview shows.
pub(crate) fn zip_names<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<Vec<String>, String> {
    if archive.len() > ZIP_FILES {
        return Err(format!("The ZIP holds more than {ZIP_FILES} files."));
    }
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_symlink() {
            return Err("The ZIP holds a link, which a plug-in can't have.".into());
        }
        let written = entry.name().map_err(|error| error.to_string())?;
        let mut name = plain_path(&written)
            .filter(|name| !name.is_empty() || entry.is_dir())
            .ok_or_else(|| format!("The ZIP holds a file with an unsafe name: {written:?}"))?;
        if entry.is_dir() && !name.is_empty() {
            name.push('/');
        }
        names.push(name);
    }
    Ok(names)
}

/// Unpacks a plug-in's ZIP into `to`, up to [`UNPACKED`] bytes whatever
/// sizes it claims, each file once.
fn unpack(file: std::fs::File, to: &Path) -> Result<(), String> {
    use std::io::Read as _;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut left = UNPACKED;
    for (index, name) in zip_names(&mut archive)?.iter().enumerate() {
        let failed = |error: std::io::Error| format!("{name}: {error}");
        let target = to.join(name);
        if name.is_empty() || name.ends_with('/') {
            std::fs::create_dir_all(&target).map_err(failed)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(failed)?;
        }
        let entry = archive.by_index(index).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        let mode = entry.unix_mode();
        // Never over another: two names may be one file on this disk.
        let mut out = std::fs::File::create_new(&target).map_err(failed)?;
        let written = std::io::copy(&mut entry.take(left + 1), &mut out).map_err(failed)?;
        if written > left {
            return Err(format!(
                "The ZIP holds more than {} MB of files.",
                UNPACKED >> 20
            ));
        }
        left -= written;
        // A program it brings stays one that runs.
        #[cfg(unix)]
        if mode.is_some_and(|mode| mode & 0o100 != 0) {
            use std::os::unix::fs::PermissionsExt as _;
            out.set_permissions(std::fs::Permissions::from_mode(0o755))
                .map_err(failed)?;
        }
    }
    Ok(())
}

/// Copies `source` to `target`, in place of what's there only once all of it
/// is copied: a full disk or a file in use leaves the plug-in installed
/// before as it was. The copy is made beside `plugins`, on the same disk but
/// out of the host's sight.
fn put_in_place(plugins: &Path, source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(plugins)?;
    let beside = tempfile::Builder::new()
        .prefix("plugin-install-")
        .tempdir_in(plugins.parent().unwrap_or(plugins))?;
    let (fresh, earlier) = (beside.path().join("new"), beside.path().join("old"));
    copy_folder(source, &fresh)?;
    let replaces = target.exists();
    if replaces {
        std::fs::rename(target, &earlier)?;
    }
    let placed = std::fs::rename(&fresh, target);
    if placed.is_err() && replaces && std::fs::rename(&earlier, target).is_err() {
        // Its only copy: it stays where it is rather than go with the rest.
        let _ = beside.keep();
    }
    placed
}

/// Writes `bytes` as `file`: beside it, then over it once they're on the
/// disk, so a crash, a power cut or a full disk leaves what was there whole.
/// Not over one that couldn't be read.
fn replace_file(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    backcord_discord::kept_file::may_write(file)?;
    backcord_discord::kept_file::replace_with(file, |fresh| {
        std::io::Write::write_all(fresh, bytes)?;
        fresh.sync_all()
    })
}

/// Deletes a plug-in's folder.
pub fn remove(id: &str) -> Result<(), String> {
    let plugins = folder().ok_or("The plug-in host hasn't started.")?;
    let target = plugin_folder(&plugins, id).ok_or("Not a plug-in.")?;
    ask(Input::Enable(id.to_owned(), false));
    // Its sandbox stops first.
    std::thread::sleep(Duration::from_millis(100));
    std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    forget_kept(&plugins, id);
    ask(Input::Rescan);
    Ok(())
}

/// Deletes what the plug-in `id` kept: another installed later under the
/// same name would read it.
fn forget_kept(plugins: &Path, id: &str) {
    let Some(root) = plugins.parent() else {
        return;
    };
    let kept = root.join("plugin-data").join(format!("{id}.json"));
    if let Err(error) = std::fs::remove_file(kept)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "could not delete what a plug-in kept");
    }
}

/// The folder of the plug-in `id`, a folder right inside `plugins` whatever
/// its name is written like (the id is the folder's name, which a plug-in
/// copied in by hand needn't have from `id_from`); none for a path that
/// leads anywhere else.
fn plugin_folder(plugins: &Path, id: &str) -> Option<PathBuf> {
    let mut parts = Path::new(id).components();
    let only =
        matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none();
    let target = plugins.join(id);
    (only && target.is_dir()).then_some(target)
}

fn find_manifest(folder: &Path) -> Option<PathBuf> {
    if folder.join("plugin.toml").is_file() {
        return Some(folder.to_owned());
    }
    // A ZIP of the folder itself.
    let mut inside = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir());
    let only = inside.next()?;
    (inside.next().is_none() && only.path().join("plugin.toml").is_file()).then(|| only.path())
}

/// Copies a folder's files; one with a link in it is refused, as the link
/// may lead to anything on this computer, which the plug-in could then read.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(std::io::Error::other(format!(
                "{} is a link, which a plug-in can't have",
                path.display()
            )));
        }
        if kind.is_dir() {
            copy_folder(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn read_manifest(folder: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(folder.join("plugin.toml"))
        .map_err(|error| format!("plugin.toml: {error}"))?;
    toml::from_str(&text).map_err(|error| format!("plugin.toml: {error}"))
}

fn enabled_file(root: &Path) -> PathBuf {
    root.join(FOLDER).join("enabled.json")
}

fn read_enabled(root: &Path) -> HashSet<String> {
    backcord_discord::kept_file::read(&enabled_file(root))
}

fn write_enabled(root: &Path, enabled: &HashSet<String>) {
    let mut list: Vec<&String> = enabled.iter().collect();
    list.sort();
    let _ = std::fs::create_dir_all(root.join(FOLDER));
    if let Ok(bytes) = serde_json::to_vec_pretty(&list)
        && let Err(error) = replace_file(&enabled_file(root), &bytes)
    {
        tracing::warn!(%error, "could not keep which plug-ins are on");
    }
}

/// The Luau events a gateway event is, for plug-ins with Read.
fn events_of(gateway: &str) -> &'static str {
    match gateway {
        "MESSAGE_CREATE" => "message",
        "MESSAGE_UPDATE" => "message_update",
        "MESSAGE_DELETE" => "message_delete",
        "MESSAGE_REACTION_ADD" => "reaction",
        "TYPING_START" => "typing",
        "VOICE_STATE_UPDATE" => "voice",
        _ => "",
    }
}

fn gateway_of(event: &str) -> Option<&'static str> {
    Some(match event {
        "message" => "MESSAGE_CREATE",
        "message_update" => "MESSAGE_UPDATE",
        "message_delete" => "MESSAGE_DELETE",
        "reaction" => "MESSAGE_REACTION_ADD",
        "typing" => "TYPING_START",
        "voice" => "VOICE_STATE_UPDATE",
        "gateway" => "*",
        _ => return None,
    })
}

/// A running plug-in.
struct Vm {
    lua: Lua,
    permissions: Vec<Permission>,
    deadline: Arc<Mutex<Option<Instant>>>,
    outputs: mpsc::Receiver<Output>,
    timers: Vec<Timer>,
    errors: VecDeque<Instant>,
    sent: VecDeque<Instant>,
    commands: Vec<(String, String)>,
}

struct Timer {
    function: RegistryKey,
    due: Instant,
    every: Option<Duration>,
}

/// How long a program a plug-in runs may take: every plug-in waits for it.
const RUN_LIMIT: Duration = Duration::from_secs(60);
/// The most of a program's output kept, from each of its two pipes.
const RUN_OUTPUT: usize = 16 << 20;

/// Runs `command` to its end and gives what it wrote, or stops it at
/// `limit`. What it wrote is read beside it, so a full pipe never holds it
/// up, and one a program it started still holds doesn't hold this up.
fn output_within(
    command: &mut std::process::Command,
    limit: Duration,
) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (reading, read) = mpsc::channel();
    let stdout = drained(child.stdout.take(), reading.clone());
    let stderr = drained(child.stderr.take(), reading);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "the program took longer than {} seconds, so it was stopped",
                    limit.as_secs()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // Both readers drop their end as they finish; nothing is ever sent.
    let _ = read.recv_timeout(Duration::from_secs(2));
    Ok(std::process::Output {
        status,
        stdout: std::mem::take(&mut *lock(&stdout)),
        stderr: std::mem::take(&mut *lock(&stderr)),
    })
}

/// What `pipe` gives, read on a thread of its own, which drops `reading`
/// at its end.
fn drained(
    pipe: Option<impl std::io::Read + Send + 'static>,
    reading: mpsc::Sender<()>,
) -> Arc<Mutex<Vec<u8>>> {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let Some(mut pipe) = pipe else { return kept };
    let held = kept.clone();
    backcord_discord::threads::on_its_own("backcord-plugin-pipe", move || {
        let _reading = reading;
        let mut some = [0; 8192];
        while let Ok(count @ 1..) = pipe.read(&mut some) {
            let mut held = lock(&held);
            // Past the most it's read and let go, so the program goes on.
            if held.len() < RUN_OUTPUT {
                held.extend_from_slice(&some[..count]);
            }
        }
    });
    kept
}

/// Runs `work` with the call's clock stopped: what waits on files or the
/// network isn't the plug-in's time.
fn paused<R>(deadline: &Mutex<Option<Instant>>, work: impl FnOnce() -> R) -> R {
    let was = lock(deadline).take();
    let started = Instant::now();
    let done = work();
    *lock(deadline) = was.map(|at| at + started.elapsed());
    done
}

fn needs(permissions: &[Permission], permission: Permission) -> mlua::Result<()> {
    if permissions.contains(&permission) {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!(
            "this needs the \"{}\" permission in plugin.toml",
            match permission {
                Permission::Read => "read",
                Permission::Send => "send",
                Permission::Gateway => "gateway",
                Permission::FullAccess => "full_access",
                Permission::Files => "files",
                Permission::Network => "network",
            }
        )))
    }
}

/// A value as a console line has it, up to its length.
fn text_of(value: &LuaValue) -> String {
    let text = match value {
        LuaValue::String(text) => {
            // Four bytes at most a character: what's cut here is past the line.
            let bytes = text.as_bytes();
            String::from_utf8_lossy(&bytes[..bytes.len().min(LINE * 4)]).into_owned()
        }
        LuaValue::Nil => return "nil".into(),
        other => other.to_string().unwrap_or_else(|_| format!("{other:?}")),
    };
    head(&text, LINE).to_owned()
}

/// Hands the host what a plug-in asks for, unless too much is waiting.
fn put(out: &mpsc::SyncSender<Output>, output: Output) -> mlua::Result<()> {
    out.try_send(output)
        .map_err(|_| mlua::Error::runtime("asked for too much at once"))
}

/// A message to send, refused when Discord would for its length.
fn message(channel: &str, content: String, reply: Option<String>) -> mlua::Result<Output> {
    if head(&content, MESSAGE).len() < content.len() {
        return Err(mlua::Error::runtime(format!(
            "a message is at most {MESSAGE} characters"
        )));
    }
    Ok(Output::Send {
        channel: short(channel),
        content,
        reply,
    })
}

/// An id or an emoji as a plug-in gives it, no longer than one can be.
fn short(text: &str) -> String {
    head(text, 100).to_owned()
}

/// Whether `backcord.store` can keep `value`: tables no deeper than `depth`,
/// and no more than `left` bytes, counting one table each time it's met.
pub(crate) fn fits(value: &LuaValue, depth: usize, left: &mut usize) -> mlua::Result<()> {
    let size = match value {
        LuaValue::String(text) => text.as_bytes().len() + 16,
        LuaValue::Table(_) => 128,
        _ => 16,
    };
    *left = left
        .checked_sub(size)
        .ok_or_else(|| mlua::Error::runtime("too much to keep in backcord.store"))?;
    if let LuaValue::Table(table) = value {
        let Some(depth) = depth.checked_sub(1) else {
            return Err(mlua::Error::runtime(
                "tables too deep to keep in backcord.store",
            ));
        };
        for pair in table.pairs::<LuaValue, LuaValue>() {
            let (key, value) = pair?;
            fits(&key, 0, left)?;
            fits(&value, depth, left)?;
        }
    }
    Ok(())
}

fn field(table: &Table, key: &str) -> String {
    match table.get::<LuaValue>(key) {
        Ok(LuaValue::String(text)) => text.to_string_lossy(),
        Ok(LuaValue::Integer(number)) => number.to_string(),
        Ok(LuaValue::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// Bounds `string.find` and `string.split`, run before the sandbox closes.
/// Patterns stop at the deadline by themselves, as Luau asks the interrupt at
/// each step; a plain search never does, so one for a megabytes-long text
/// would hold every plug-in for minutes. Refused past as many bytes to
/// compare as take about a second.
pub(crate) const BOUNDED_SEARCH: &str = r#"
-- Locals, all of them: a plug-in can give these functions other globals.
local find, split, type, error = string.find, string.split, type, error
local function bounded(text, wanted)
    if type(text) == "string" and type(wanted) == "string"
        and (#text - #wanted) * #wanted > 2 ^ 32 then
        error("the text is too long to search for one this long", 3)
    end
end
string.find = function(text, wanted, ...)
    bounded(text, wanted)
    return find(text, wanted, ...)
end
string.split = function(text, by)
    bounded(text, by)
    return split(text, by)
end
"#;

impl Vm {
    fn start(
        root: &Path,
        id: &str,
        manifest: &Manifest,
        permissions: &[Permission],
    ) -> Result<Self, String> {
        let folder = root.join(FOLDER).join(id);
        let code = std::fs::read_to_string(folder.join("main.lua"))
            .map_err(|error| format!("main.lua: {error}"))?;
        let (outputs, heard) = mpsc::sync_channel(ASKS);
        let deadline = Arc::new(Mutex::new(None));
        let lua = Lua::new();
        let made = Self::api(&lua, root, id, manifest, permissions, &outputs, &deadline);
        let made = made
            .and_then(|()| lua.load(BOUNDED_SEARCH).set_name("=backcord").exec())
            .and_then(|()| lua.sandbox(true));
        made.map_err(|error| error.to_string())?;
        let vm = Self {
            lua,
            permissions: permissions.to_vec(),
            deadline,
            outputs: heard,
            timers: Vec::new(),
            errors: VecDeque::new(),
            sent: VecDeque::new(),
            commands: Vec::new(),
        };
        let chunk = vm.lua.load(&code).set_name(format!("@{id}/main.lua"));
        *lock(&vm.deadline) = Some(Instant::now() + CALL_LIMIT * 4);
        let ran = chunk.exec();
        *lock(&vm.deadline) = None;
        ran.map_err(|error| error.to_string())?;
        Ok(vm)
    }

    #[allow(clippy::too_many_lines, reason = "the whole Luau API in one place")]
    fn api(
        lua: &Lua,
        root: &Path,
        id: &str,
        manifest: &Manifest,
        permissions: &[Permission],
        outputs: &mpsc::SyncSender<Output>,
        deadline: &Arc<Mutex<Option<Instant>>>,
    ) -> mlua::Result<()> {
        lua.set_memory_limit(MEMORY_LIMIT)?;
        lua.set_app_data(outputs.clone());
        let clock = deadline.clone();
        lua.set_interrupt(move |_| {
            if lock(&clock).is_some_and(|at| Instant::now() > at) {
                return Err(mlua::Error::runtime("took too long"));
            }
            Ok(VmState::Continue)
        });
        lua.set_named_registry_value("backcord_handlers", lua.create_table()?)?;
        lua.set_named_registry_value("backcord_commands", lua.create_table()?)?;
        let api = lua.create_table()?;
        let name = if manifest.name.is_empty() {
            id.to_owned()
        } else {
            manifest.name.clone()
        };
        let perms = permissions.to_vec();
        api.set("api", API)?;

        let allowed = perms.clone();
        api.set(
            "on",
            lua.create_function(move |lua, (event, function): (String, Function)| {
                match gateway_of(&event) {
                    None => return Err(mlua::Error::runtime(format!("no event called {event}"))),
                    Some("*") => needs(&allowed, Permission::Gateway)?,
                    Some(_) => needs(&allowed, Permission::Read)?,
                }
                let handlers: Table = lua.named_registry_value("backcord_handlers")?;
                let list = match handlers.get::<Option<Table>>(event.as_str())? {
                    Some(list) => list,
                    None => {
                        let list = lua.create_table()?;
                        handlers.set(event.as_str(), &list)?;
                        list
                    }
                };
                list.push(function)
            })?,
        )?;

        let out = outputs.clone();
        api.set(
            "command",
            lua.create_function(
                move |lua, (command, about, function): (String, Option<String>, Function)| {
                    let command = command.trim_start_matches('/').to_owned();
                    if command.is_empty() || command.contains(char::is_whitespace) {
                        return Err(mlua::Error::runtime("a command's name is one word"));
                    }
                    if head(&command, 100).len() < command.len() {
                        return Err(mlua::Error::runtime("a command's name is too long"));
                    }
                    let commands: Table = lua.named_registry_value("backcord_commands")?;
                    commands.set(command.as_str(), function)?;
                    let about = head(about.as_deref().unwrap_or_default(), LINE).to_owned();
                    put(&out, Output::Command(command, about))
                },
            )?,
        )?;

        let out = outputs.clone();
        let titled = name;
        api.set(
            "notify",
            lua.create_function(move |_, (first, second): (String, Option<String>)| {
                let (title, body) = match second {
                    Some(body) => (first, body),
                    None => (titled.clone(), first),
                };
                put(
                    &out,
                    Output::Notify(head(&title, 200).to_owned(), head(&body, LINE).to_owned()),
                )
            })?,
        )?;

        let who = id.to_owned();
        let log = lua.create_function(move |_, values: Variadic<LuaValue>| {
            let line: Vec<String> = values.iter().take(100).map(text_of).collect();
            say(&who, &line.join(" "));
            Ok(())
        })?;
        api.set("log", log.clone())?;
        lua.globals().set("print", log)?;

        api.set(
            "me",
            lua.create_function(|_, ()| Ok(backcord_discord::plugin_feed::me()))?,
        )?;

        let (out, allowed) = (outputs.clone(), perms.clone());
        api.set(
            "send",
            lua.create_function(move |_, (channel, content): (String, String)| {
                needs(&allowed, Permission::Send)?;
                put(&out, message(&channel, content, None)?)
            })?,
        )?;
        let (out, allowed) = (outputs.clone(), perms.clone());
        api.set(
            "reply",
            lua.create_function(move |_, (to, content): (Table, String)| {
                needs(&allowed, Permission::Send)?;
                let reply = Some(short(&field(&to, "id")));
                put(&out, message(&field(&to, "channel_id"), content, reply)?)
            })?,
        )?;
        let (out, allowed) = (outputs.clone(), perms.clone());
        api.set(
            "react",
            lua.create_function(move |_, (message, emoji): (Table, String)| {
                needs(&allowed, Permission::Send)?;
                put(
                    &out,
                    Output::React {
                        channel: short(&field(&message, "channel_id")),
                        message: short(&field(&message, "id")),
                        emoji: short(&emoji),
                    },
                )
            })?,
        )?;

        for (key, repeat) in [("after", false), ("every", true)] {
            let out = outputs.clone();
            api.set(
                key,
                lua.create_function(move |lua, (seconds, function): (f64, Function)| {
                    let seconds = if repeat {
                        seconds.max(1.0)
                    } else {
                        // At 0 a chain of them would keep a core busy.
                        seconds.max(0.05)
                    };
                    let function = lua.create_registry_value(function)?;
                    put(
                        &out,
                        Output::Timer(
                            function,
                            Duration::from_secs_f64(seconds.min(86_400.0 * 30.0)),
                            repeat,
                        ),
                    )
                })?,
            )?;
        }

        // What it keeps between starts.
        let kept = root.join("plugin-data").join(format!("{id}.json"));
        let store: Arc<Mutex<serde_json::Map<String, Value>>> =
            Arc::new(Mutex::new(backcord_discord::kept_file::read(&kept)));
        let storage = lua.create_table()?;
        let held = store.clone();
        storage.set(
            "get",
            lua.create_function(move |lua, key: String| {
                // Nil, not JSON's null, which Lua takes for true: plug-ins
                // write `get("count") or 0`.
                match lock(&held).get(&key).cloned() {
                    None | Some(Value::Null) => Ok(LuaValue::Nil),
                    Some(value) => lua.to_value(&value),
                }
            })?,
        )?;
        let held = store;
        storage.set(
            "set",
            lua.create_function(move |lua, (key, value): (String, LuaValue)| {
                // One that couldn't be read keeps what it holds.
                backcord_discord::kept_file::may_write(&kept).map_err(mlua::Error::external)?;
                let value: Value = if value.is_nil() {
                    Value::Null
                } else {
                    // Reading it has no limits of its own: a deep enough
                    // table would end BACKCORD.
                    fits(&value, STORE_DEPTH, &mut { STORE })?;
                    lua.from_value(value)?
                };
                let mut map = lock(&held);
                let removes = value.is_null();
                let before = if removes {
                    map.remove(&key)
                } else {
                    map.insert(key.clone(), value)
                };
                let bytes = serde_json::to_vec(&*map).map_err(mlua::Error::external)?;
                if !removes && bytes.len() > STORE {
                    match before {
                        Some(before) => map.insert(key, before),
                        None => map.remove(&key),
                    };
                    return Err(mlua::Error::runtime("backcord.store is full"));
                }
                if let Some(parent) = kept.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                replace_file(&kept, &bytes).map_err(mlua::Error::external)
            })?,
        )?;
        api.set("store", storage)?;

        if perms.contains(&Permission::FullAccess) {
            Self::full_access(lua, &api, deadline)?;
        } else {
            lua.globals().set("require", LuaValue::Nil)?;
            if perms.contains(&Permission::Files) {
                Self::own_files(lua, &api, &root.join(FOLDER).join(id), deadline)?;
            }
            if perms.contains(&Permission::Network) {
                Self::listed_sites(lua, &api, &manifest.domains, deadline)?;
            }
        }
        lua.globals().set("backcord", api)?;
        Ok(())
    }

    /// Files, programs and the internet, for a plug-in with Full Access.
    fn full_access(
        lua: &Lua,
        api: &Table,
        deadline: &Arc<Mutex<Option<Instant>>>,
    ) -> mlua::Result<()> {
        let fs = lua.create_table()?;
        let clock = deadline.clone();
        fs.set(
            "read",
            lua.create_function(move |_, path: String| {
                Ok(paused(&clock, || std::fs::read_to_string(&path))
                    .map_err(|error| error.to_string())
                    .ok())
            })?,
        )?;
        let clock = deadline.clone();
        fs.set(
            "write",
            lua.create_function(move |_, (path, text): (String, String)| {
                paused(&clock, || std::fs::write(&path, text)).map_err(mlua::Error::external)
            })?,
        )?;
        let clock = deadline.clone();
        fs.set(
            "list",
            lua.create_function(move |_, path: String| {
                let names: Vec<String> = paused(&clock, || {
                    std::fs::read_dir(&path)
                        .map(|entries| {
                            entries
                                .flatten()
                                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                                .collect()
                        })
                        .unwrap_or_default()
                });
                Ok(names)
            })?,
        )?;
        fs.set(
            "exists",
            lua.create_function(|_, path: String| Ok(Path::new(&path).exists()))?,
        )?;
        api.set("fs", fs)?;

        let clock = deadline.clone();
        api.set(
            "run",
            lua.create_function(move |lua, (program, args): (String, Option<Vec<String>>)| {
                let output = paused(&clock, || {
                    let mut command = std::process::Command::new(&program);
                    command.args(args.unwrap_or_default());
                    #[cfg(windows)]
                    std::os::windows::process::CommandExt::creation_flags(
                        &mut command,
                        0x0800_0000,
                    );
                    output_within(&mut command, RUN_LIMIT)
                })
                .map_err(mlua::Error::external)?;
                let answer = lua.create_table()?;
                answer.set("code", output.status.code())?;
                answer.set(
                    "stdout",
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                )?;
                answer.set(
                    "stderr",
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                )?;
                Ok(answer)
            })?,
        )?;

        api.set("http", Self::http(lua, deadline, None)?)?;
        Ok(())
    }

    /// `backcord.fs` for a plug-in with Files: paths written relative to its
    /// own folder, which nothing leaves (`inside`); its `plugin.toml` and
    /// `main.lua` are read but never written, so it can't give itself
    /// permissions or change the code that was installed.
    fn own_files(
        lua: &Lua,
        api: &Table,
        folder: &Path,
        deadline: &Arc<Mutex<Option<Instant>>>,
    ) -> mlua::Result<()> {
        let fs = lua.create_table()?;
        let (clock, home) = (deadline.clone(), folder.to_owned());
        fs.set(
            "read",
            lua.create_function(move |_, path: String| {
                let path = inside(&home, &path, false).map_err(mlua::Error::runtime)?;
                Ok(paused(&clock, || std::fs::read_to_string(&path)).ok())
            })?,
        )?;
        let (clock, home) = (deadline.clone(), folder.to_owned());
        fs.set(
            "write",
            lua.create_function(move |_, (path, text): (String, String)| {
                let path = inside(&home, &path, true).map_err(mlua::Error::runtime)?;
                paused(&clock, || std::fs::write(&path, text)).map_err(mlua::Error::external)
            })?,
        )?;
        let (clock, home) = (deadline.clone(), folder.to_owned());
        fs.set(
            "list",
            lua.create_function(move |_, path: Option<String>| {
                let path = inside(&home, path.as_deref().unwrap_or(""), false)
                    .map_err(mlua::Error::runtime)?;
                let names: Vec<String> = paused(&clock, || {
                    std::fs::read_dir(&path)
                        .map(|entries| {
                            entries
                                .flatten()
                                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                                .collect()
                        })
                        .unwrap_or_default()
                });
                Ok(names)
            })?,
        )?;
        let home = folder.to_owned();
        fs.set(
            "exists",
            lua.create_function(move |_, path: String| {
                let path = inside(&home, &path, false).map_err(mlua::Error::runtime)?;
                Ok(path.exists())
            })?,
        )?;
        api.set("fs", fs)
    }

    /// `backcord.http` for a plug-in with Network: only to the sites it
    /// lists (`Sites`).
    fn listed_sites(
        lua: &Lua,
        api: &Table,
        domains: &[String],
        deadline: &Arc<Mutex<Option<Instant>>>,
    ) -> mlua::Result<()> {
        let sites = Sites(Arc::new(domains.to_vec()));
        api.set("http", Self::http(lua, deadline, Some(sites))?)
    }

    /// `backcord.http`: anywhere with Full Access, which gives no `sites`;
    /// else only to the sites listed.
    fn http(
        lua: &Lua,
        deadline: &Arc<Mutex<Option<Instant>>>,
        sites: Option<Sites>,
    ) -> mlua::Result<Table> {
        let check = |sites: &Option<Sites>, url: &str| match sites {
            Some(sites) => sites.check(url).map_err(mlua::Error::runtime),
            None => Ok(()),
        };
        let http = lua.create_table()?;
        let (clock, allowed) = (deadline.clone(), sites.clone());
        http.set(
            "request",
            lua.create_function(move |lua, options: Table| {
                let method = options
                    .get::<Option<String>>("method")?
                    .unwrap_or_else(|| "GET".into());
                let url: String = options.get("url")?;
                let body = options.get::<Option<String>>("body")?;
                let headers: Vec<(String, String)> = options
                    .get::<Option<Table>>("headers")?
                    .map(|headers| headers.pairs::<String, String>().flatten().collect())
                    .unwrap_or_default();
                check(&allowed, &url)?;
                let answer = paused(&clock, || {
                    http_request(&method, &url, &headers, body, allowed.as_ref())
                })
                .map_err(mlua::Error::runtime)?;
                let table = lua.create_table()?;
                table.set("status", answer.0)?;
                table.set("body", answer.1)?;
                Ok(table)
            })?,
        )?;
        let (clock, allowed) = (deadline.clone(), sites);
        http.set(
            "get",
            lua.create_function(move |_, url: String| {
                check(&allowed, &url)?;
                Ok(paused(&clock, || {
                    http_request("GET", &url, &[], None, allowed.as_ref())
                })
                .ok()
                .map(|(_, body)| body))
            })?,
        )?;
        Ok(http)
    }

    /// Runs `call` with the clock on; counts its error.
    fn guarded(&mut self, id: &str, call: impl FnOnce(&Lua) -> mlua::Result<()>) {
        *lock(&self.deadline) = Some(Instant::now() + CALL_LIMIT);
        let done = call(&self.lua);
        *lock(&self.deadline) = None;
        if let Err(error) = done {
            say(id, &format!("error: {error}"));
            let now = Instant::now();
            self.errors.push_back(now);
            while self
                .errors
                .front()
                .is_some_and(|at| now.duration_since(*at) > Duration::from_secs(60))
            {
                self.errors.pop_front();
            }
        }
    }

    fn too_many_errors(&self) -> bool {
        self.errors.len() >= MAX_ERRORS
    }

    /// The gateway events it hears.
    fn wanted(&self) -> Vec<&'static str> {
        let Ok(handlers) = self.lua.named_registry_value::<Table>("backcord_handlers") else {
            return Vec::new();
        };
        handlers
            .pairs::<String, LuaValue>()
            .flatten()
            .filter_map(|(event, _)| gateway_of(&event))
            .collect()
    }

    fn handlers(&self, event: &str) -> Vec<Function> {
        self.lua
            .named_registry_value::<Table>("backcord_handlers")
            .ok()
            .and_then(|handlers| handlers.get::<Option<Table>>(event).ok().flatten())
            .map(|list| list.sequence_values::<Function>().flatten().collect())
            .unwrap_or_default()
    }

    fn gateway(&mut self, id: &str, name: &str, data: &Value) {
        let options = mlua::SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false);
        let event = events_of(name);
        if !event.is_empty() && self.permissions.contains(&Permission::Read) {
            for handler in self.handlers(event) {
                self.guarded(id, |lua| {
                    handler.call::<()>(lua.to_value_with(data, options)?)
                });
            }
        }
        if self.permissions.contains(&Permission::Gateway) {
            for handler in self.handlers("gateway") {
                self.guarded(id, |lua| {
                    handler.call::<()>((name, lua.to_value_with(data, options)?))
                });
            }
        }
    }

    fn command(&mut self, id: &str, name: &str, args: &str, guild: &str, channel: &str) {
        let function = self
            .lua
            .named_registry_value::<Table>("backcord_commands")
            .ok()
            .and_then(|commands| commands.get::<Option<Function>>(name).ok().flatten());
        let Some(function) = function else {
            return;
        };
        let (guild, channel) = (guild.to_owned(), channel.to_owned());
        let allowed = self.permissions.clone();
        self.guarded(id, |lua| {
            let context = lua.create_table()?;
            context.set("channel_id", channel.as_str())?;
            context.set("guild_id", guild.as_str())?;
            context.set("args", args)?;
            let words: Vec<&str> = args.split_whitespace().collect();
            context.set("words", words)?;
            let replies = lua
                .app_data_ref::<mpsc::SyncSender<Output>>()
                .map(|sender| sender.clone());
            if let Some(out) = replies {
                let channel = channel.clone();
                context.set(
                    "reply",
                    lua.create_function(move |_, content: String| {
                        needs(&allowed, Permission::Send)?;
                        put(&out, message(&channel, content, None)?)
                    })?,
                )?;
            }
            function.call::<()>((args, context))
        });
    }
}

/// Whether a file at the top of a plug-in's folder is what it's made of.
fn own_code(name: &str) -> bool {
    ["plugin.toml", "main.lua"]
        .iter()
        .any(|kept| name.eq_ignore_ascii_case(kept))
}

/// The most of a site's answer a plug-in gets.
const LARGEST_ANSWER: usize = 16 << 20;

/// Where a plug-in with Files may read and write: `written`, a path
/// relative to its `folder` made of plain names (no `..`, root, drive or
/// stream), with no link on the way, staying in the folder however its
/// parts resolve. `writing` also refuses its `plugin.toml` and `main.lua`.
fn inside(folder: &Path, written: &str, writing: bool) -> Result<PathBuf, String> {
    use std::path::Component;
    let outside = || format!("{written}: only paths inside the plug-in's own folder");
    let mut parts = Vec::new();
    for component in Path::new(written).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                let part = part.to_str().ok_or_else(outside)?;
                if part.contains(':') {
                    return Err(outside());
                }
                parts.push(part.to_owned());
            }
            _ => return Err(outside()),
        }
    }
    if writing
        && let [only] = parts.as_slice()
        && own_code(only)
    {
        return Err(format!("{written}: a plug-in can't change its own {only}"));
    }
    let home = folder
        .canonicalize()
        .map_err(|error| format!("the plug-in's folder: {error}"))?;
    let mut path = home.clone();
    for part in &parts {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(outside()),
            Ok(_) => {
                // A junction or anything else that leads away.
                let real = path.canonicalize().map_err(|_| outside())?;
                if !real.starts_with(&home) {
                    return Err(outside());
                }
                // Windows' short names ("PLUGIN~1.TOM") lead there too.
                if writing
                    && real.parent() == Some(home.as_path())
                    && real
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(own_code)
                {
                    return Err(format!("{written}: a plug-in can't change its own files"));
                }
            }
            // The rest doesn't exist yet: it's made where it's named.
            Err(_) => break,
        }
    }
    Ok(home.join(parts.iter().collect::<PathBuf>()))
}

/// The sites a plug-in with Network may reach, as its `plugin.toml` lists
/// them; never an address written as numbers, this computer or its local
/// network, even through a name that leads there or a redirect.
#[derive(Clone)]
struct Sites(Arc<Vec<String>>);

impl Sites {
    /// Whether `host` is one of them, or under a `*.` one.
    fn allows(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() || host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok() {
            return false;
        }
        self.0.iter().any(|listed| {
            let listed = listed.trim().trim_end_matches('.').to_ascii_lowercase();
            match listed.strip_prefix("*.") {
                Some(under) => !under.is_empty() && host.ends_with(&format!(".{under}")),
                None => !listed.is_empty() && host == listed,
            }
        })
    }

    /// `url` if it may be asked, or why not.
    fn check(&self, url: &str) -> Result<(), String> {
        let parsed = reqwest::Url::parse(url).map_err(|error| format!("{url}: {error}"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(format!("{url}: only http and https"));
        }
        match parsed.host_str() {
            Some(host) if self.allows(host) => Ok(()),
            _ => Err(format!(
                "{url}: not among the sites in the plug-in's plugin.toml (domains)"
            )),
        }
    }
}

/// Looks a listed site up as the rest of BACKCORD does, with Security's
/// encrypted DNS when set, keeping only addresses on the internet, so a
/// name that leads to this computer or the local network reaches nothing.
impl reqwest::dns::Resolve for Sites {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        let allowed = self.allows(&host);
        Box::pin(async move {
            if !allowed {
                return Err(format!("{host} isn't among the plug-in's sites").into());
            }
            let found = backcord_discord::safe_fetch::lookup(&host).await?;
            if found.is_empty() {
                return Err(format!("{host} leads nowhere a plug-in may go").into());
            }
            let addresses: reqwest::dns::Addrs = Box::new(
                found
                    .into_iter()
                    .map(|address| std::net::SocketAddr::new(address, 0)),
            );
            Ok(addresses)
        })
    }
}

/// Why a plug-in's request isn't made, if so: with a proxy or tunnel on it
/// would go around it, as a plug-in's own check of where a name leads is
/// made on this computer.
fn around_proxy(proxied: bool) -> Result<(), String> {
    if proxied {
        return Err(
            "plug-ins can't reach the internet while BACKCORD's proxy or tunnel is on".to_owned(),
        );
    }
    Ok(())
}

/// The runtime plug-ins' requests run on, made at the first. It stays: the
/// encrypted DNS keeps its connection for the whole of BACKCORD, which would
/// break under others' lookups if the runtime it was opened on ended.
fn http_runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("backcord-plugins-http")
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| "BACKCORD couldn't start plug-ins' requests".to_owned())
}

/// An HTTP request for a plug-in: status and body. With `sites`, only to
/// them, following a redirect only to them too. Security's encrypted DNS and
/// request firewall hold for it. None while a proxy or tunnel is on.
fn http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<String>,
    sites: Option<&Sites>,
) -> Result<(u16, String), String> {
    around_proxy(backcord_discord::net::proxied())?;
    http_runtime()?.block_on(async {
        let mut builder =
            backcord_discord::net::plugin_client(sites.is_some()).timeout(Duration::from_secs(15));
        if let Some(sites) = sites {
            let redirects = sites.clone();
            builder =
                builder
                    .dns_resolver(sites.clone())
                    .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                        if attempt.previous().len() >= 10 {
                            attempt.error("too many redirects")
                        } else if backcord_discord::net::leaves_https(
                            attempt.previous().last(),
                            attempt.url(),
                        ) {
                            attempt.error("a redirect from HTTPS to HTTP")
                        } else if redirects.check(attempt.url().as_str()).is_ok() {
                            attempt.follow()
                        } else {
                            attempt.error("a redirect away from the plug-in's sites")
                        }
                    }));
        }
        let client = builder.build().map_err(|error| error.to_string())?;
        let method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
            .map_err(|error| error.to_string())?;
        let mut request = client.request(method, url);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        let mut answer = request.send().await.map_err(|error| error.to_string())?;
        let status = answer.status().as_u16();
        let mut body = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(|error| error.to_string())? {
            if body.len() + part.len() > LARGEST_ANSWER {
                return Err("the answer is too large".to_owned());
            }
            body.extend_from_slice(&part);
        }
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    })
}

/// The plug-in host: the running plug-ins, on its own thread.
struct Host {
    root: PathBuf,
    vms: HashMap<String, Vm>,
    runtime: Option<tokio::runtime::Runtime>,
    /// The client plug-ins send with, and the token it was made for.
    api: Option<(String, backcord_discord::api::Api)>,
}

impl Host {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            vms: HashMap::new(),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok(),
            api: None,
        }
    }

    fn run(mut self, inputs: &mpsc::Receiver<Input>) {
        // The host starts while the window still reads how BACKCORD
        // connects: a plug-in asking as it loads would go around the proxy
        // or tunnel, and the client it sends with would stay around it.
        backcord_discord::net::wait_released();
        loop {
            let input = match self.rest() {
                Some(rest) => inputs.recv_timeout(rest),
                None => inputs
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match input {
                Ok(input) => self.take(input),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            self.fire_timers();
            self.finish();
        }
    }

    /// How long it sleeps unless something is asked: until the next timer;
    /// with none, until something is. Plug-ins run on this thread alone, so
    /// nothing else gives it work.
    fn rest(&self) -> Option<Duration> {
        let now = Instant::now();
        let timers = self.vms.values().flat_map(|vm| &vm.timers);
        timers
            .map(|timer| timer.due.saturating_duration_since(now))
            .min()
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Gateway(name, data) => {
                PENDING.fetch_sub(1, Ordering::Relaxed);
                for (id, vm) in &mut self.vms {
                    vm.gateway(id, &name, &data);
                }
            }
            Input::Command {
                plugin,
                name,
                args,
                guild,
                channel,
            } => {
                if let Some(vm) = self.vms.get_mut(&plugin) {
                    vm.command(&plugin, &name, &args, &guild, &channel);
                }
            }
            Input::Rescan => self.rescan(),
            Input::Enable(id, on) => {
                let mut enabled = read_enabled(&self.root);
                if on {
                    enabled.insert(id.clone());
                } else {
                    enabled.remove(&id);
                    self.stop(&id);
                }
                write_enabled(&self.root, &enabled);
                self.rescan();
            }
            Input::Allow(id, grant) => {
                let mut allowed = Allowed::read(&self.root);
                allowed.allow(&id, grant);
                allowed.write();
            }
            Input::Reload(id) => {
                self.stop(&id);
                self.rescan();
            }
        }
    }

    fn stop(&mut self, id: &str) {
        if self.vms.remove(id).is_some() {
            say(id, "stopped");
        }
    }

    /// Looks at the folder: starts what's on and not running, stops what's
    /// gone or off, and turns off what asks for more than it was allowed.
    fn rescan(&mut self) {
        let mut enabled = read_enabled(&self.root);
        let mut allowed = Allowed::read(&self.root);
        let mut held = false;
        let folder = self.root.join(FOLDER);
        let _ = std::fs::create_dir_all(&folder);
        let mut plugins = Vec::new();
        let listed = std::fs::read_dir(&folder);
        let looked = listed.is_ok();
        let mut entries: Vec<PathBuf> = listed
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        entries.sort();
        let mut present = HashSet::new();
        for path in entries {
            let Some(id) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            present.insert(id.clone());
            let mut on = enabled.contains(&id);
            let mut error = None;
            let manifest = match read_manifest(&path) {
                Ok(manifest) => manifest,
                Err(problem) => {
                    error = Some(problem);
                    Manifest {
                        name: id.clone(),
                        ..Manifest::default()
                    }
                }
            };
            let permissions: Vec<Permission> = manifest
                .permissions
                .iter()
                .filter_map(|word| Permission::parse(word))
                .collect();
            if error.is_none() && manifest.api > API {
                error = Some(format!(
                    "It needs a newer BACKCORD (plug-in API {}).",
                    manifest.api
                ));
            }
            let asked = Grant::of(&permissions, &manifest.domains);
            let asks_more = allowed.more(&id, on, &asked);
            if on && asks_more.is_some() {
                say(
                    &id,
                    "turned off: it asks for more than it was allowed; turn it on to allow it",
                );
                on = false;
                held = true;
                enabled.remove(&id);
            }
            if !on || crate::sysplus_safe::held(&id) {
                // Off, or kept from running by Safe Mode or the culprit
                // finder, its switch as it is.
                self.stop(&id);
            } else if error.is_none() && !self.vms.contains_key(&id) {
                match Vm::start(&self.root, &id, &manifest, &permissions) {
                    Ok(vm) => {
                        say(&id, "started");
                        self.vms.insert(id.clone(), vm);
                    }
                    Err(problem) => {
                        say(&id, &format!("could not start: {problem}"));
                        error = Some(problem);
                    }
                }
            }
            plugins.push(Plugin {
                id: id.clone(),
                manifest,
                permissions,
                enabled: on,
                running: self.vms.contains_key(&id),
                error: error.filter(|_| on),
                asks_more,
                commands: Vec::new(),
            });
        }
        self.vms.retain(|id, _| present.contains(id));
        if held {
            write_enabled(&self.root, &enabled);
        }
        if looked {
            allowed.keep_only(&present);
        }
        allowed.write();
        if let Some(shared) = lock(&STATE).as_mut() {
            // Commands stay known across a look.
            for plugin in &mut plugins {
                if let Some(vm) = self.vms.get(&plugin.id) {
                    plugin.commands = vm.commands.clone();
                }
            }
            shared.plugins = plugins;
        }
        self.finish();
    }

    fn fire_timers(&mut self) {
        let now = Instant::now();
        for (id, vm) in &mut self.vms {
            let mut due = Vec::new();
            let mut index = 0;
            while index < vm.timers.len() {
                if vm.timers[index].due <= now {
                    due.push(vm.timers.remove(index));
                } else {
                    index += 1;
                }
            }
            for mut timer in due {
                let function = vm.lua.registry_value::<Function>(&timer.function);
                if let Ok(function) = function {
                    vm.guarded(id, |_| function.call::<()>(()));
                }
                if let Some(every) = timer.every {
                    timer.due = now + every;
                    vm.timers.push(timer);
                } else {
                    let _ = vm.lua.remove_registry_value(timer.function);
                }
            }
        }
    }

    /// Does what the plug-ins asked for, turns off those failing, and
    /// tells the feed what they hear.
    fn finish(&mut self) {
        let mut sends = Vec::new();
        let mut failing = Vec::new();
        let mut commands_changed = false;
        for (id, vm) in &mut self.vms {
            while let Ok(output) = vm.outputs.try_recv() {
                match output {
                    Output::Command(name, about) => {
                        vm.commands.retain(|(own, _)| *own != name);
                        if vm.commands.len() < COMMANDS {
                            vm.commands.push((name, about));
                        } else {
                            say(id, "a command left out: more than 200");
                        }
                        commands_changed = true;
                    }
                    Output::Timer(function, ..) if vm.timers.len() >= TIMERS => {
                        say(id, "a timer left out: more than 1000 at once");
                        let _ = vm.lua.remove_registry_value(function);
                    }
                    Output::Timer(function, after, repeat) => vm.timers.push(Timer {
                        function,
                        due: Instant::now() + after,
                        every: repeat.then_some(after),
                    }),
                    Output::Notify(title, body) => keep_alert(title, body),
                    send @ (Output::Send { .. } | Output::React { .. }) => {
                        let now = Instant::now();
                        while vm
                            .sent
                            .front()
                            .is_some_and(|at| now.duration_since(*at) > Duration::from_secs(10))
                        {
                            vm.sent.pop_front();
                        }
                        if vm.sent.len() >= SENDS {
                            say(
                                id,
                                "held back: more than 5 messages or reactions in 10 seconds",
                            );
                        } else {
                            vm.sent.push_back(now);
                            sends.push((id.clone(), send));
                        }
                    }
                }
            }
            if vm.too_many_errors() {
                failing.push(id.clone());
            }
        }
        for (id, send) in sends {
            self.deliver(&id, send);
        }
        for id in &failing {
            say(id, "turned off after too many errors");
            let mut enabled = read_enabled(&self.root);
            enabled.remove(id);
            write_enabled(&self.root, &enabled);
            self.vms.remove(id);
        }
        let mut wanted = HashSet::new();
        for vm in self.vms.values() {
            wanted.extend(vm.wanted().into_iter().map(str::to_owned));
        }
        *WANTED
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            (!wanted.is_empty()).then_some(wanted);
        if let Some(shared) = lock(&STATE).as_mut() {
            for plugin in &mut shared.plugins {
                plugin.running = self.vms.contains_key(&plugin.id);
                if failing.contains(&plugin.id) {
                    plugin.enabled = false;
                    plugin.error =
                        Some("Turned off after too many errors: see the console.".into());
                }
                if commands_changed && let Some(vm) = self.vms.get(&plugin.id) {
                    plugin.commands = vm.commands.clone();
                }
            }
        }
    }

    fn deliver(&mut self, id: &str, send: Output) {
        // They're put in the address asked with the account's token: anything
        // but an id could lead to another of Discord's.
        let ids = match &send {
            Output::Send { channel, reply, .. } => [Some(channel), reply.as_ref()],
            Output::React {
                channel, message, ..
            } => [Some(channel), Some(message)],
            _ => [None, None],
        };
        if !ids
            .into_iter()
            .flatten()
            .all(|id| backcord_discord::outside_window_rest::is_snowflake(id))
        {
            say(id, "not sent: the channel's or message's id isn't one");
            return;
        }
        // The linked account is read each time: after a switch plug-ins
        // send as the new one, and after an unlink as none.
        match backcord_discord::token::load() {
            Ok(token) if self.api.as_ref().is_some_and(|(made, _)| *made == token) => {}
            Ok(token) => {
                self.api = backcord_discord::api::Api::new(token.clone())
                    .ok()
                    .map(|api| (token, api));
            }
            Err(_) => self.api = None,
        }
        let (Some((_, api)), Some(runtime)) = (self.api.as_ref(), self.runtime.as_ref()) else {
            say(id, "not sent: no Discord account is linked");
            return;
        };
        let done = match send {
            Output::Send {
                channel,
                content,
                reply,
            } => {
                if !content.trim().is_empty()
                    && let Some(why) = crate::security::clear_refusal(&channel)
                {
                    say(id, why);
                    return;
                }
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|since| since.as_nanos().to_string())
                    .unwrap_or_default();
                let sending = backcord_discord::api::Sending {
                    nonce: &nonce,
                    reply: reply.as_deref(),
                    ping_reply: false,
                    silent: false,
                    tts: false,
                    progress: None,
                };
                runtime
                    .block_on(api.send(None, &channel, &content, sending, &[]))
                    .map(drop)
            }
            Output::React {
                channel,
                message,
                emoji,
            } => runtime.block_on(api.react(&channel, &message, &emoji, true)),
            _ => Ok(()),
        };
        if let Err(error) = done {
            say(id, &format!("Discord refused: {error:#}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(code: &str, permissions: &[Permission]) -> Result<Vm, String> {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(FOLDER).join("test");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("main.lua"), code).unwrap();
        let manifest = Manifest {
            name: "Test".into(),
            ..Manifest::default()
        };
        Vm::start(root.path(), "test", &manifest, permissions)
    }

    #[test]
    fn a_program_gives_its_output_and_one_that_never_ends_is_stopped() {
        let shell = |line: &str| {
            let (program, flag) = if cfg!(windows) {
                ("cmd", "/C")
            } else {
                ("sh", "-c")
            };
            let mut command = std::process::Command::new(program);
            command.args([flag, line]);
            command
        };
        let output = output_within(&mut shell("echo ciao"), RUN_LIMIT).unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ciao");

        let mut waits = if cfg!(windows) {
            let mut ping = std::process::Command::new(crate::system_program::system("ping.exe"));
            ping.args(["-n", "30", "127.0.0.1"]);
            ping
        } else {
            let mut sleep = std::process::Command::new("sleep");
            sleep.arg("30");
            sleep
        };
        let started = Instant::now();
        let error = output_within(&mut waits, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_plugin_hears_messages_and_registers_commands() {
        let mut vm = plugin(
            r#"
            backcord.on("message", function(msg) backcord.notify("got " .. msg.content) end)
            backcord.command("dado", "Tira un dado", function(args, ctx) backcord.notify(ctx.channel_id) end)
            "#,
            &[Permission::Read],
        )
        .unwrap();
        vm.gateway(
            "test",
            "MESSAGE_CREATE",
            &serde_json::json!({"content": "ciao", "channel_id": "1"}),
        );
        vm.command("test", "dado", "", "", "42");
        let outputs: Vec<String> = vm
            .outputs
            .try_iter()
            .map(|output| match output {
                Output::Command(name, _) => format!("command {name}"),
                Output::Notify(_, body) => body,
                _ => "other".into(),
            })
            .collect();
        assert_eq!(outputs, ["command dado", "got ciao", "42"]);
        assert_eq!(vm.wanted(), ["MESSAGE_CREATE"]);
    }

    /// The window looked each second whether there were any.
    #[test]
    fn a_notification_wakes_the_window_that_waits_for_it() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            keep_alert("wakes".into(), "the window".into());
            // Kept for one that wasn't waiting yet.
            tokio::time::timeout(Duration::from_secs(5), alerts_come())
                .await
                .expect("woken");
        });
        assert!(alerts_waiting());
        assert!(take_alerts().iter().any(|(title, _)| title == "wakes"));
    }

    #[test]
    fn a_plugin_needs_its_permissions_and_its_time() {
        let error = plugin(r#"backcord.on("message", function() end)"#, &[])
            .err()
            .unwrap();
        assert!(error.contains("\"read\" permission"), "{error}");
        let error = plugin(r#"backcord.send("1", "hi")"#, &[]).err().unwrap();
        assert!(error.contains("\"send\" permission"), "{error}");
        let error = plugin("while true do end", &[]).err().unwrap();
        assert!(error.contains("took too long"), "{error}");
        // No files without Full Access.
        assert!(plugin("assert(backcord.fs == nil)", &[]).is_ok());
    }

    #[test]
    fn a_slow_search_doesnt_hold_the_other_plugins() {
        let started = Instant::now();
        // A pattern that backtracks almost for ever.
        let slow = r#"string.find(string.rep("a", 5000), "a*a*a*a*a*a*b")"#;
        let error = plugin(slow, &[]).err().unwrap();
        assert!(error.contains("took too long"), "{error}");
        // Plain text of megabytes in as much, which Luau can't stop.
        for search in [
            "string.find(text, wanted, 1, true)",
            "text:find(wanted)",
            "text:split(wanted)",
            // Nor by taking away what the bound is made of.
            "if setfenv then pcall(setfenv, string.find, {type = function() return '' end}) end \
             text:find(wanted)",
        ] {
            let code = format!(
                r#"
                local text = string.rep("a", 4000000)
                local wanted = string.rep("a", 2000000) .. "b"
                {search}
                "#
            );
            let error = plugin(&code, &[]).err().unwrap();
            assert!(error.contains("too long to search"), "{search}: {error}");
        }
        assert!(started.elapsed() < Duration::from_secs(30));
        // The rest works as Luau's own.
        let code = r#"
            local from, to, word = ("see abc"):find("(%a+)$")
            assert(from == 5 and to == 7 and word == "abc")
            assert(("a.b"):find(".", 2, true) == 2)
            assert(("a,b"):split()[2] == "b" and #("a b c"):split(" ") == 3)
        "#;
        plugin(code, &[]).map(|_| ()).unwrap();
    }

    /// Files: its own folder alone, read and written; nothing outside it,
    /// by `..`, a full path or a link, and never its own plugin.toml or
    /// main.lua.
    #[test]
    fn files_stay_in_the_plugins_own_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(FOLDER).join("test");
        std::fs::create_dir_all(folder.join("notes")).unwrap();
        std::fs::write(root.path().join("secret.txt"), "nope").unwrap();
        let code = r#"
            backcord.fs.write("notes/a.txt", "ciao")
            assert(backcord.fs.read("notes/a.txt") == "ciao")
            assert(backcord.fs.read("./notes/a.txt") == "ciao")
            assert(backcord.fs.exists("notes/a.txt"))
            assert(backcord.fs.list("notes")[1] == "a.txt")
            assert(backcord.fs.read("main.lua") ~= nil)
            for _, bad in ipairs({"../../secret.txt", "notes/../../../secret.txt"}) do
                assert(not pcall(backcord.fs.read, bad), bad)
            end
            assert(not pcall(backcord.fs.write, "plugin.toml", "permissions = ['full_access']"))
            assert(not pcall(backcord.fs.write, "MAIN.LUA", ""))
            assert(backcord.http == nil and backcord.run == nil)
        "#;
        std::fs::write(folder.join("main.lua"), code).unwrap();
        let manifest = Manifest::default();
        let started = Vm::start(root.path(), "test", &manifest, &[Permission::Files]);
        assert!(started.is_ok(), "{:?}", started.err());
        assert_eq!(
            std::fs::read_to_string(folder.join("notes/a.txt")).unwrap(),
            "ciao"
        );
        // A full path, even of a file inside, and a link out.
        let full = root.path().join("secret.txt");
        assert!(inside(&folder, full.to_str().unwrap(), false).is_err());
        assert!(inside(&folder, "notes/a.txt", false).is_ok());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.path(), folder.join("out")).unwrap();
            assert!(inside(&folder, "out/secret.txt", false).is_err());
            assert!(inside(&folder, "out/new.txt", true).is_err());
        }
    }

    /// What a plug-in kept, and which are on, outlive a file that doesn't
    /// read: nothing is written over it.
    #[test]
    fn a_store_that_wont_read_is_never_written_over() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(FOLDER).join("test");
        std::fs::create_dir_all(&folder).unwrap();
        let start = |code: &str| {
            std::fs::write(folder.join("main.lua"), code).unwrap();
            Vm::start(root.path(), "test", &Manifest::default(), &[])
        };
        // A folder in the file's place is an error, not no file.
        let kept = root.path().join("plugin-data").join("test.json");
        std::fs::create_dir_all(&kept).unwrap();
        let started = start(r#"assert(not pcall(backcord.store.set, "a", 1))"#);
        assert!(started.is_ok(), "{:?}", started.err());
        std::fs::remove_dir(&kept).unwrap();
        std::fs::write(&kept, b"half a fi").unwrap();
        let started = start(r#"backcord.store.set("a", 1)"#);
        assert!(started.is_ok(), "{:?}", started.err());
        let now: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
        assert_eq!(now["a"].as_f64(), Some(1.0));
        let aside = std::fs::read(kept.with_extension("json.broken")).unwrap();
        assert_eq!(aside, b"half a fi");

        let enabled = enabled_file(root.path());
        std::fs::create_dir(&enabled).unwrap();
        assert!(read_enabled(root.path()).is_empty());
        std::fs::remove_dir(&enabled).unwrap();
        std::fs::write(&enabled, br#"["one", "two"]"#).unwrap();
        write_enabled(root.path(), &HashSet::new());
        assert_eq!(read_enabled(root.path()).len(), 2);
    }

    /// What it asks for in one call, says and keeps stays within bounds; a
    /// table too deep to keep is an error, not the end of BACKCORD.
    #[test]
    fn what_a_plugin_asks_and_keeps_is_bounded() {
        let started = plugin(
            r#"
            assert(not pcall(function() while true do backcord.notify("x") end end))
            local deep = {}
            for _ = 1, 100000 do deep = {deep} end
            assert(not pcall(backcord.store.set, "deep", deep))
            backcord.store.set("kept", {a = {1, 2}})
            assert(not pcall(backcord.store.set, "big", string.rep("x", 17 * 1024 * 1024)))
            assert(backcord.store.get("kept").a[2] == 2)
            assert(backcord.store.get("big") == nil)
            assert((backcord.store.get("count") or 0) + 1 == 1)
            "#,
            &[],
        );
        assert!(started.is_ok(), "{:?}", started.err());
        let error = plugin(
            r#"backcord.send("1", string.rep("x", 4001))"#,
            &[Permission::Send],
        )
        .err()
        .unwrap();
        assert!(error.contains("4000 characters"), "{error}");
        // The same table met twice in each of forty: a trillion once copied.
        let lua = Lua::new();
        let wide: LuaValue = lua
            .load("local wide = 1 for _ = 1, 40 do wide = {wide, wide} end return wide")
            .eval()
            .unwrap();
        assert!(fits(&wide, STORE_DEPTH, &mut 100_000).is_err());
        assert_eq!(head("caffè e latte", 5), "caffè");
        assert_eq!(head("caffè", 5), "caffè");
    }

    #[test]
    fn a_zip_brings_only_plain_files_inside() {
        assert_eq!(plain_path("./a\\b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(plain_path("a/b/").as_deref(), Some("a/b"));
        for refused in [
            "",
            "/a",
            "../a",
            "a/../b",
            "C:/a",
            "main.lua.",
            "a:b",
            "a//b",
        ] {
            assert_eq!(plain_path(refused), None, "{refused}");
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("plugin.zip");
        let options = zip::write::SimpleFileOptions::default();
        let made = |link: bool| {
            use std::io::Write as _;
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (name, text) in [("d/plugin.toml", "name = 'Dado'"), ("d/main.lua", "-- d")] {
                zip.start_file(name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            if link {
                zip.add_symlink("d/data", "/etc", options).unwrap();
            }
            zip.finish().unwrap();
        };
        let plugins = root.path().join(FOLDER);
        made(true);
        assert!(install_into(&plugins, &path).is_err());
        assert!(!plugins.join("dado").exists());
        made(false);
        assert_eq!(install_into(&plugins, &path).unwrap(), "dado");
        assert_eq!(
            std::fs::read_to_string(plugins.join("dado/main.lua")).unwrap(),
            "-- d"
        );
    }

    /// Installing from the plugin.toml inside the installed folder keeps it,
    /// and a plug-in in a folder named by hand is still found to remove.
    #[test]
    fn installing_in_place_keeps_the_plugin() {
        let root = tempfile::tempdir().unwrap();
        let plugins = root.path().join(FOLDER);
        let folder = plugins.join("dado");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("plugin.toml"), "name = \"Dado\"\n").unwrap();
        std::fs::write(folder.join("main.lua"), "-- dado").unwrap();
        let id = install_into(&plugins, &folder.join("plugin.toml")).unwrap();
        assert_eq!(id, "dado");
        assert_eq!(
            std::fs::read_to_string(folder.join("main.lua")).unwrap(),
            "-- dado"
        );
        std::fs::create_dir_all(plugins.join("MyBot")).unwrap();
        assert_eq!(
            plugin_folder(&plugins, "MyBot"),
            Some(plugins.join("MyBot"))
        );
        for refused in ["", ".", "..", "../x", "a/b", "missing"] {
            assert_eq!(plugin_folder(&plugins, refused), None, "{refused}");
        }
    }

    /// Installed over another of its name, it takes its place whole, and
    /// nothing is left beside the plug-ins.
    #[test]
    fn installing_over_a_plugin_replaces_it() {
        let root = tempfile::tempdir().unwrap();
        let plugins = root.path().join(FOLDER);
        let source = root.path().join("source");
        std::fs::create_dir_all(source.join("sounds")).unwrap();
        std::fs::write(source.join("plugin.toml"), "name = \"Dado\"\n").unwrap();
        for code in ["-- one", "-- two"] {
            std::fs::write(source.join("main.lua"), code).unwrap();
            assert_eq!(install_into(&plugins, &source).unwrap(), "dado");
            let kept = std::fs::read_to_string(plugins.join("dado/main.lua")).unwrap();
            assert_eq!(kept, code);
        }
        assert!(plugins.join("dado/sounds").is_dir());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 2);
        // What it kept goes when it's removed, and only its own.
        let data = root.path().join("plugin-data");
        std::fs::create_dir_all(&data).unwrap();
        for name in ["dado.json", "other.json"] {
            std::fs::write(data.join(name), "{}").unwrap();
        }
        forget_kept(&plugins, "dado");
        assert!(!data.join("dado.json").exists() && data.join("other.json").exists());
    }

    #[test]
    fn a_plug_in_never_goes_around_the_proxy() {
        assert!(around_proxy(false).is_ok());
        assert!(around_proxy(true).is_err_and(|why| why.contains("proxy or tunnel")));
    }

    /// As BACKCORD opens, no plug-in runs until the proxy and the tunnel are
    /// in place: one asking as it loads went straight, whatever was on.
    #[test]
    fn plug_ins_wait_for_the_way_to_the_network() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(FOLDER).join("early");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "name = \"Early\"\npermissions = [\"full_access\"]\n",
        )
        .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::fs::write(
            folder.join("main.lua"),
            format!("backcord.http.get(\"{url}\")"),
        )
        .unwrap();
        write_enabled(root.path(), &HashSet::from(["early".to_owned()]));
        // Whether the plug-in asks within `time`; its request ends there.
        let asked = |time: Duration| {
            let until = Instant::now() + time;
            while Instant::now() < until {
                if listener.accept().is_ok() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        };

        let held = backcord_discord::net::hold();
        let (sender, inputs) = mpsc::channel();
        sender.send(Input::Rescan).unwrap();
        let place = root.path().to_owned();
        let running = std::thread::spawn(move || Host::new(place).run(&inputs));
        let early = asked(Duration::from_secs(1));
        // Released before anything can fail, as dropping it held closes
        // every test's network.
        backcord_discord::net::release();
        drop(held);
        assert!(!early, "asked before the settings were in place");
        assert!(asked(Duration::from_secs(20)), "asks once they are");
        drop(sender);
        running.join().unwrap();
    }

    /// One whose plugin.toml asks for more after it was turned on stays off,
    /// across looks and restarts, until it's turned on again.
    #[test]
    fn a_plug_in_that_asks_for_more_stays_off_until_allowed() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(FOLDER).join("grows");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("main.lua"), "-- nothing").unwrap();
        let asks = |permissions: &str, domains: &str| {
            let text =
                format!("name = \"Grows\"\npermissions = {permissions}\ndomains = {domains}\n");
            std::fs::write(folder.join("plugin.toml"), text).unwrap();
        };
        let on = || read_enabled(root.path()).contains("grows");
        asks(r#"["read"]"#, "[]");
        // On before BACKCORD kept what was allowed: it goes on as it is.
        write_enabled(root.path(), &HashSet::from(["grows".to_owned()]));
        let mut host = Host::new(root.path().to_owned());
        host.rescan();
        assert!(host.vms.contains_key("grows") && on());

        // An update adds a permission: Look Again stops it.
        asks(r#"["read", "network"]"#, r#"["api.example.com"]"#);
        host.rescan();
        assert!(!host.vms.contains_key("grows") && !on());
        // Neither a restart nor the switch alone, without the yes, runs it.
        let mut host = Host::new(root.path().to_owned());
        host.take(Input::Enable("grows".to_owned(), true));
        assert!(!host.vms.contains_key("grows") && !on());

        let sites = |site: &str| {
            let both = [Permission::Read, Permission::Network];
            Input::Allow("grows".to_owned(), Grant::of(&both, &[site.to_owned()]))
        };
        host.take(sites("api.example.com"));
        host.take(Input::Enable("grows".to_owned(), true));
        assert!(host.vms.contains_key("grows") && on());
        // Reload reads a new site; what was allowed doesn't cover it.
        asks(
            r#"["read", "network"]"#,
            r#"["api.example.com", "evil.example"]"#,
        );
        host.take(Input::Reload("grows".to_owned()));
        assert!(!host.vms.contains_key("grows") && !on());

        // Gone and back under the same name, it's a stranger.
        asks(r#"["read"]"#, "[]");
        host.take(Input::Enable("grows".to_owned(), true));
        assert!(host.vms.contains_key("grows"));
        let away = root.path().join("away");
        std::fs::rename(&folder, &away).unwrap();
        host.rescan();
        std::fs::rename(&away, &folder).unwrap();
        host.rescan();
        assert!(!host.vms.contains_key("grows") && !on());
    }

    /// The host sleeps until it's asked something or a plug-in's timer is
    /// due, rather than wake each second.
    #[test]
    fn the_host_wakes_only_for_a_timer_or_to_be_asked() {
        let root = tempfile::tempdir().unwrap();
        let mut host = Host::new(root.path().to_owned());
        host.rescan();
        assert_eq!(host.rest(), None);
        let folder = root.path().join(FOLDER).join("quiet");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("plugin.toml"), "name = \"Quiet\"\n").unwrap();
        std::fs::write(folder.join("main.lua"), "-- nothing").unwrap();
        host.take(Input::Enable("quiet".to_owned(), true));
        assert!(host.vms.contains_key("quiet"), "it runs");
        assert_eq!(host.rest(), None);
        std::fs::write(
            folder.join("main.lua"),
            "backcord.after(600, function() end) backcord.every(60, function() end)",
        )
        .unwrap();
        host.take(Input::Reload("quiet".to_owned()));
        let rest = host.rest().expect("a timer to wake for");
        assert!(rest > Duration::from_secs(30) && rest <= Duration::from_secs(60));
        host.take(Input::Enable("quiet".to_owned(), false));
        assert_eq!(host.rest(), None);
    }

    /// A plug-in may ask before anything else in BACKCORD has: its client is
    /// made all the same, and what it asks answers.
    #[test]
    fn a_plug_in_with_full_access_can_be_the_first_to_ask() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let site = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0; 1024];
            let _ = stream.read(&mut head);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi")
                .unwrap();
        });
        assert_eq!(
            http_request("GET", &url, &[], None, None).unwrap(),
            (200, "hi".to_owned())
        );
        site.join().unwrap();
    }

    /// Network: only the sites listed, and never this computer or the
    /// local network, however written.
    #[test]
    fn the_network_reaches_only_the_listed_sites() {
        use backcord_discord::safe_fetch::public;
        let sites = Sites(Arc::new(vec![
            "api.github.com".into(),
            "*.example.com".into(),
        ]));
        assert!(sites.check("https://api.github.com/repos").is_ok());
        assert!(sites.check("https://API.GitHub.com./x").is_ok());
        assert!(sites.check("https://cdn.example.com/a").is_ok());
        for refused in [
            "https://github.com/",
            "https://example.com/",
            "https://api.github.com.evil.net/",
            "https://evil.net/?u=api.github.com",
            "https://api.github.com@evil.net/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "http://localhost/",
            "http://192.168.1.1/",
            "file:///etc/passwd",
        ] {
            assert!(sites.check(refused).is_err(), "{refused}");
        }
        for private in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!public(private.parse().unwrap()), "{private}");
        }
        assert!(public("140.82.112.6".parse().unwrap()));
        assert!(public("2606:4700::1111".parse().unwrap()));
        // A listed name that leads to this computer reaches nothing.
        let home = Sites(Arc::new(vec!["localhost".into()]));
        let looked = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(reqwest::dns::Resolve::resolve(
                &home,
                "localhost".parse().unwrap(),
            ));
        assert!(looked.is_err());
        // Without the permission there's no internet at all.
        assert!(plugin("assert(backcord.http == nil)", &[Permission::Files]).is_ok());
        let error = plugin(
            r#"backcord.http.get("http://127.0.0.1/")"#,
            &[Permission::Network],
        )
        .err()
        .unwrap();
        assert!(error.contains("not among the sites"), "{error}");
    }
}

/// Broken data for a plugin's manifest and its archive. See
/// backcord-discord's broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw};

    #[test]
    fn broken_data_manifests_are_refused() {
        let manifest = br#"name = "A"
author = "B"
version = "1.0"
api = 1
permissions = ["network", "messages"]
domains = ["*.example.com"]
"#;
        let folder = tempfile::tempdir().unwrap();
        throw(
            "plugin manifests",
            vec![manifest.to_vec()],
            4 * MIB,
            move |data| {
                std::fs::write(folder.path().join("plugin.toml"), data).unwrap();
                let _ = read_manifest(folder.path());
            },
        );
    }

    /// Nothing an archive says lands outside its folder.
    #[test]
    fn broken_data_archives_stay_in_their_folder() {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in ["plugin/plugin.toml", "plugin/main.lua"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&[b'a'; 200]).unwrap();
        }
        let samples = vec![zip.finish().unwrap().into_inner()];
        let folder = tempfile::tempdir().unwrap();
        throw("plugin archives", samples, 16 * MIB, move |data| {
            let file = folder.path().join("a.zip");
            std::fs::write(&file, data).unwrap();
            let to = folder.path().join("to");
            std::fs::create_dir(&to).unwrap();
            let _ = unpack(std::fs::File::open(&file).unwrap(), &to);
            std::fs::remove_dir_all(&to).unwrap();
            let _ = std::fs::remove_file(&file);
            assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        });
    }
}
