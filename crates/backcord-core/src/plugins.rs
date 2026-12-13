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
    sync::{Arc, Mutex, OnceLock, RwLock, mpsc},
    time::{Duration, Instant},
};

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
/// The gateway events a running plug-in hears; "*" for all.
static WANTED: RwLock<Option<HashSet<String>>> = RwLock::new(None);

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

/// A line in the plug-ins' console, and BACKCORD's log.
fn say(plugin: &str, line: &str) {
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
        if wanted {
            ask(Input::Gateway(name.to_owned(), Arc::new(data.clone())));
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

/// Turns a plug-in on or off.
pub fn set_enabled(id: &str, on: bool) {
    if let Some(shared) = lock(&STATE).as_mut()
        && let Some(plugin) = shared.plugins.iter_mut().find(|plugin| plugin.id == id)
    {
        plugin.enabled = on;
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
        let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
        archive
            .extract(staging.path())
            .map_err(|error| error.to_string())?;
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
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    }
    copy_folder(&source, &target).map_err(|error| error.to_string())?;
    Ok(id)
}

/// Deletes a plug-in's folder.
pub fn remove(id: &str) -> Result<(), String> {
    let plugins = folder().ok_or("The plug-in host hasn't started.")?;
    let target = plugin_folder(&plugins, id).ok_or("Not a plug-in.")?;
    ask(Input::Enable(id.to_owned(), false));
    // Its sandbox stops first.
    std::thread::sleep(Duration::from_millis(100));
    std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    ask(Input::Rescan);
    Ok(())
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

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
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
    std::fs::read(enabled_file(root))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_enabled(root: &Path, enabled: &HashSet<String>) {
    let mut list: Vec<&String> = enabled.iter().collect();
    list.sort();
    let _ = std::fs::create_dir_all(root.join(FOLDER));
    if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
        let _ = std::fs::write(enabled_file(root), bytes);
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

fn text_of(value: &LuaValue) -> String {
    match value {
        LuaValue::String(text) => text.to_string_lossy(),
        LuaValue::Nil => "nil".into(),
        other => other.to_string().unwrap_or_else(|_| format!("{other:?}")),
    }
}

fn field(table: &Table, key: &str) -> String {
    match table.get::<LuaValue>(key) {
        Ok(LuaValue::String(text)) => text.to_string_lossy(),
        Ok(LuaValue::Integer(number)) => number.to_string(),
        Ok(LuaValue::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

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
        let (outputs, heard) = mpsc::channel();
        let deadline = Arc::new(Mutex::new(None));
        let lua = Lua::new();
        let made = Self::api(&lua, root, id, manifest, permissions, &outputs, &deadline);
        let made = made.and_then(|()| lua.sandbox(true));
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
        outputs: &mpsc::Sender<Output>,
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
                    let commands: Table = lua.named_registry_value("backcord_commands")?;
                    commands.set(command.as_str(), function)?;
                    let _ = out.send(Output::Command(command, about.unwrap_or_default()));
                    Ok(())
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
                let _ = out.send(Output::Notify(title, body));
                Ok(())
            })?,
        )?;

        let who = id.to_owned();
        let log = lua.create_function(move |_, values: Variadic<LuaValue>| {
            let line: Vec<String> = values.iter().map(text_of).collect();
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
                let _ = out.send(Output::Send {
                    channel,
                    content,
                    reply: None,
                });
                Ok(())
            })?,
        )?;
        let (out, allowed) = (outputs.clone(), perms.clone());
        api.set(
            "reply",
            lua.create_function(move |_, (message, content): (Table, String)| {
                needs(&allowed, Permission::Send)?;
                let _ = out.send(Output::Send {
                    channel: field(&message, "channel_id"),
                    content,
                    reply: Some(field(&message, "id")),
                });
                Ok(())
            })?,
        )?;
        let (out, allowed) = (outputs.clone(), perms.clone());
        api.set(
            "react",
            lua.create_function(move |_, (message, emoji): (Table, String)| {
                needs(&allowed, Permission::Send)?;
                let _ = out.send(Output::React {
                    channel: field(&message, "channel_id"),
                    message: field(&message, "id"),
                    emoji,
                });
                Ok(())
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
                        seconds.max(0.0)
                    };
                    let function = lua.create_registry_value(function)?;
                    let _ = out.send(Output::Timer(
                        function,
                        Duration::from_secs_f64(seconds.min(86_400.0 * 30.0)),
                        repeat,
                    ));
                    Ok(())
                })?,
            )?;
        }

        // What it keeps between starts.
        let kept = root.join("plugin-data").join(format!("{id}.json"));
        let store: Arc<Mutex<serde_json::Map<String, Value>>> = Arc::new(Mutex::new(
            std::fs::read(&kept)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default(),
        ));
        let storage = lua.create_table()?;
        let held = store.clone();
        storage.set(
            "get",
            lua.create_function(move |lua, key: String| {
                let value = lock(&held).get(&key).cloned().unwrap_or(Value::Null);
                lua.to_value(&value)
            })?,
        )?;
        let held = store;
        storage.set(
            "set",
            lua.create_function(move |lua, (key, value): (String, LuaValue)| {
                let value: Value = if value.is_nil() {
                    Value::Null
                } else {
                    lua.from_value(value)?
                };
                let mut map = lock(&held);
                if value.is_null() {
                    map.remove(&key);
                } else {
                    map.insert(key, value);
                }
                if let Some(parent) = kept.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                serde_json::to_vec(&*map)
                    .ok()
                    .map(|bytes| std::fs::write(&kept, bytes))
                    .transpose()
                    .map_err(mlua::Error::external)?;
                Ok(())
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
                    command.output()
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
                .app_data_ref::<mpsc::Sender<Output>>()
                .map(|sender| sender.clone());
            if let Some(out) = replies {
                let channel = channel.clone();
                context.set(
                    "reply",
                    lua.create_function(move |_, content: String| {
                        needs(&allowed, Permission::Send)?;
                        let _ = out.send(Output::Send {
                            channel: channel.clone(),
                            content,
                            reply: None,
                        });
                        Ok(())
                    })?,
                )?;
            }
            function.call::<()>((args, context))
        });
    }
}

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
        && ["plugin.toml", "main.lua"]
            .iter()
            .any(|kept| only.eq_ignore_ascii_case(kept))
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

/// Whether `address` is out on the internet: not this computer, the local
/// network, link-local, multicast, reserved or documentation ranges.
fn public(address: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first == 0x2001 && v6.segments()[1] == 0x0db8)
                // NAT64, which carries an IPv4 address inside.
                || (first == 0x0064 && v6.segments()[1] == 0xff9b))
        }
    }
}

/// Looks a listed site up, keeping only addresses on the internet, so a
/// name that leads to this computer or the local network reaches nothing.
impl reqwest::dns::Resolve for Sites {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        let allowed = self.allows(&host);
        Box::pin(async move {
            if !allowed {
                return Err(format!("{host} isn't among the plug-in's sites").into());
            }
            let found: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|address| public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err(format!("{host} leads nowhere a plug-in may go").into());
            }
            let addresses: reqwest::dns::Addrs = Box::new(found.into_iter());
            Ok(addresses)
        })
    }
}

/// An HTTP request for a plug-in: status and body. With `sites`, only to
/// them, through no proxy, following a redirect only to them too.
fn http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<String>,
    sites: Option<&Sites>,
) -> Result<(u16, String), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(15));
        if let Some(sites) = sites {
            let redirects = sites.clone();
            builder = builder.no_proxy().dns_resolver(sites.clone()).redirect(
                reqwest::redirect::Policy::custom(move |attempt| {
                    if attempt.previous().len() >= 10 {
                        attempt.error("too many redirects")
                    } else if redirects.check(attempt.url().as_str()).is_ok() {
                        attempt.follow()
                    } else {
                        attempt.error("a redirect away from the plug-in's sites")
                    }
                }),
            );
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
        let answer = request.send().await.map_err(|error| error.to_string())?;
        let status = answer.status().as_u16();
        let text = answer.text().await.map_err(|error| error.to_string())?;
        Ok((status, text))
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
        loop {
            let now = Instant::now();
            let next = self
                .vms
                .values()
                .flat_map(|vm| vm.timers.iter().map(|timer| timer.due))
                .min()
                .map_or(Duration::from_secs(1), |due| {
                    due.saturating_duration_since(now)
                });
            match inputs.recv_timeout(next.min(Duration::from_secs(1))) {
                Ok(input) => self.take(input),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            self.fire_timers();
            self.finish();
        }
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Gateway(name, data) => {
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
    /// gone or off.
    fn rescan(&mut self) {
        let enabled = read_enabled(&self.root);
        let folder = self.root.join(FOLDER);
        let _ = std::fs::create_dir_all(&folder);
        let mut plugins = Vec::new();
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&folder)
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
            let on = enabled.contains(&id);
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
                commands: Vec::new(),
            });
        }
        self.vms.retain(|id, _| present.contains(id));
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
                        vm.commands.push((name, about));
                        commands_changed = true;
                    }
                    Output::Timer(function, after, repeat) => vm.timers.push(Timer {
                        function,
                        due: Instant::now() + after,
                        every: repeat.then_some(after),
                    }),
                    Output::Notify(title, body) => lock(&ALERTS).push((title, body)),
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

    /// Network: only the sites listed, and never this computer or the
    /// local network, however written.
    #[test]
    fn the_network_reaches_only_the_listed_sites() {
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
