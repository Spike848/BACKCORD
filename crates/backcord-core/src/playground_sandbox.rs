//! Plugin Playground's sandbox (Plugins → Plugin Playground, in
//! `crates/backcord-iced/src/plugin_playground.rs`): a Luau plug-in written in the
//! window runs here against a fake BACKCORD before it's installed. It gets
//! the same `backcord` API a real plug-in gets (`plugins.rs`), under the
//! same permissions, time limit and memory limit, but nothing it does
//! leaves the sandbox: a message it sends, a reaction, a notification, a
//! file it reads or a page it fetches is written in the console instead.
//! The events it hears are made up: a fake channel, a fake friend, what the
//! playground types.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, Table, Value as LuaValue, Variadic, VmState};
use serde_json::{Value, json};

use crate::plugins::{LINE, STORE, STORE_DEPTH, fits, head};

/// The permissions a plug-in may ask for, as `plugin.toml` writes them.
pub const PERMISSIONS: [&str; 4] = ["read", "send", "gateway", "full_access"];
/// How long one call may run, as for a real plug-in.
const CALL_LIMIT: Duration = Duration::from_millis(250);
/// How long the calls of one press may take together: they run on the
/// window's thread, which stands still meanwhile.
const PRESS_LIMIT: Duration = Duration::from_secs(1);
/// The most timers at once, as a plugin has (`plugins.rs`).
const TIMERS: usize = 1000;
/// How much memory it may hold.
const MEMORY_LIMIT: usize = 64 << 20;
/// The console's lines kept.
const LINES: usize = 300;

/// The fake app: this account, a friend, a server and its channel.
pub const ME: &str = "100000000000000001";
pub const FRIEND: &str = "100000000000000004";
pub const GUILD: &str = "300000000000000003";
pub const CHANNEL: &str = "200000000000000002";

/// What the playground starts with.
pub const EXAMPLE: &str = r#"-- A plug-in to try. It hears messages, answers !ping
-- and has a /hello command. Nothing leaves the playground.
backcord.on("message", function(message)
  if message.content == "!ping" then
    backcord.reply(message, "pong")
  end
end)

backcord.command("hello", "Says hello", function(args, context)
  local who = args ~= "" and args or "world"
  context.reply("Hello, " .. who .. "!")
end)

backcord.log("loaded")
"#;

/// What a console line tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The plug-in's own `print` or `backcord.log`.
    Log,
    /// Something it asked BACKCORD to do, which the sandbox kept.
    Did,
    Error,
    /// The playground's own words: what it fed the plug-in.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
}

/// The made-up events the playground can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fake {
    Message,
    Edit,
    Delete,
    Reaction,
    Typing,
    Voice,
}

impl Fake {
    pub const ALL: [Fake; 6] = [
        Fake::Message,
        Fake::Edit,
        Fake::Delete,
        Fake::Reaction,
        Fake::Typing,
        Fake::Voice,
    ];

    /// Its Luau event, as `backcord.on` takes it.
    pub fn event(self) -> &'static str {
        match self {
            Fake::Message => "message",
            Fake::Edit => "message_update",
            Fake::Delete => "message_delete",
            Fake::Reaction => "reaction",
            Fake::Typing => "typing",
            Fake::Voice => "voice",
        }
    }

    /// Discord's gateway event.
    pub fn gateway(self) -> &'static str {
        match self {
            Fake::Message => "MESSAGE_CREATE",
            Fake::Edit => "MESSAGE_UPDATE",
            Fake::Delete => "MESSAGE_DELETE",
            Fake::Reaction => "MESSAGE_REACTION_ADD",
            Fake::Typing => "TYPING_START",
            Fake::Voice => "VOICE_STATE_UPDATE",
        }
    }
}

type Lines = Arc<Mutex<Vec<Line>>>;
type Timers = Arc<Mutex<Vec<(RegistryKey, f64, bool)>>>;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Writes a line in the console, as long as a real plug-in's may be.
fn push(lines: &Lines, kind: Kind, text: impl AsRef<str>) {
    let text = head(text.as_ref(), LINE).to_owned();
    let mut lines = lock(lines);
    lines.push(Line { kind, text });
    let over = lines.len().saturating_sub(LINES);
    lines.drain(..over);
}

fn needs(permissions: &[String], permission: &str) -> mlua::Result<()> {
    if permissions.iter().any(|own| own == permission) {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!(
            "this needs the \"{permission}\" permission in plugin.toml"
        )))
    }
}

fn shown(value: &LuaValue) -> String {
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

/// Where a fake id points, in words.
fn place(channel: &str) -> String {
    if channel == CHANNEL {
        "#playground".to_owned()
    } else {
        format!("channel {channel}")
    }
}

/// The plug-in's events, by `backcord.on`'s name: whether it's one.
fn known_event(event: &str) -> Option<&'static str> {
    Some(match event {
        "message" | "message_update" | "message_delete" | "reaction" | "typing" | "voice" => "read",
        "gateway" => "gateway",
        _ => return None,
    })
}

/// A plug-in running in the playground.
pub struct Sandbox {
    lua: Lua,
    permissions: Vec<String>,
    deadline: Arc<Mutex<Option<Instant>>>,
    lines: Lines,
    timers: Timers,
    commands: Arc<Mutex<Vec<(String, String)>>>,
    /// The fake messages' ids so far.
    made: u64,
}

impl Sandbox {
    /// Runs `code` with `permissions`; its first lines are in the
    /// console. An error loading it is the error.
    pub fn start(code: &str, permissions: &[String]) -> Result<Self, String> {
        let permissions: Vec<String> = permissions
            .iter()
            .filter(|word| PERMISSIONS.contains(&word.as_str()))
            .cloned()
            .collect();
        let sandbox = Self {
            lua: Lua::new(),
            permissions,
            deadline: Arc::new(Mutex::new(None)),
            lines: Arc::new(Mutex::new(Vec::new())),
            timers: Arc::new(Mutex::new(Vec::new())),
            commands: Arc::new(Mutex::new(Vec::new())),
            made: 0,
        };
        sandbox.api().map_err(|error| error.to_string())?;
        sandbox
            .lua
            .load(crate::plugins::BOUNDED_SEARCH)
            .set_name("=backcord")
            .exec()
            .and_then(|()| sandbox.lua.sandbox(true))
            .map_err(|error| error.to_string())?;
        let chunk = sandbox.lua.load(code).set_name("@playground/main.lua");
        *lock(&sandbox.deadline) = Some(Instant::now() + CALL_LIMIT * 4);
        let ran = chunk.exec();
        *lock(&sandbox.deadline) = None;
        ran.map_err(|error| error.to_string())?;
        Ok(sandbox)
    }

    #[allow(clippy::too_many_lines, reason = "the whole fake API in one place")]
    fn api(&self) -> mlua::Result<()> {
        let lua = &self.lua;
        lua.set_memory_limit(MEMORY_LIMIT)?;
        let clock = self.deadline.clone();
        lua.set_interrupt(move |_| {
            if lock(&clock).is_some_and(|at| Instant::now() > at) {
                return Err(mlua::Error::runtime("took too long"));
            }
            Ok(VmState::Continue)
        });
        lua.set_named_registry_value("backcord_handlers", lua.create_table()?)?;
        lua.set_named_registry_value("backcord_commands", lua.create_table()?)?;
        let api = lua.create_table()?;
        api.set("api", crate::plugins::API)?;
        let perms = self.permissions.clone();

        let allowed = perms.clone();
        api.set(
            "on",
            lua.create_function(move |lua, (event, function): (String, Function)| {
                let Some(permission) = known_event(&event) else {
                    return Err(mlua::Error::runtime(format!("no event called {event}")));
                };
                needs(&allowed, permission)?;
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

        let (commands, lines) = (self.commands.clone(), self.lines.clone());
        api.set(
            "command",
            lua.create_function(
                move |lua, (command, about, function): (String, Option<String>, Function)| {
                    let command = command.trim_start_matches('/').to_owned();
                    if command.is_empty() || command.contains(char::is_whitespace) {
                        return Err(mlua::Error::runtime("a command's name is one word"));
                    }
                    let table: Table = lua.named_registry_value("backcord_commands")?;
                    table.set(command.as_str(), function)?;
                    let mut commands = lock(&commands);
                    commands.retain(|(own, _)| *own != command);
                    push(&lines, Kind::Did, format!("Command /{command} added"));
                    commands.push((command, about.unwrap_or_default()));
                    Ok(())
                },
            )?,
        )?;

        let lines = self.lines.clone();
        api.set(
            "notify",
            lua.create_function(move |_, (first, second): (String, Option<String>)| {
                let said = match second {
                    Some(body) => format!("{first}: {body}"),
                    None => first,
                };
                push(&lines, Kind::Did, format!("Notification: {said}"));
                Ok(())
            })?,
        )?;

        let lines = self.lines.clone();
        let log = lua.create_function(move |_, values: Variadic<LuaValue>| {
            let line: Vec<String> = values.iter().map(shown).collect();
            push(&lines, Kind::Log, line.join(" "));
            Ok(())
        })?;
        api.set("log", log.clone())?;
        lua.globals().set("print", log)?;

        api.set(
            "me",
            lua.create_function(|lua, ()| {
                lua.to_value(&json!({"id": ME, "username": "you", "global_name": "You"}))
            })?,
        )?;

        let (lines, allowed) = (self.lines.clone(), perms.clone());
        api.set(
            "send",
            lua.create_function(move |_, (channel, content): (String, String)| {
                needs(&allowed, "send")?;
                push(
                    &lines,
                    Kind::Did,
                    format!("Sent to {}: {content}", place(&channel)),
                );
                Ok(())
            })?,
        )?;
        let (lines, allowed) = (self.lines.clone(), perms.clone());
        api.set(
            "reply",
            lua.create_function(move |_, (message, content): (Table, String)| {
                needs(&allowed, "send")?;
                push(
                    &lines,
                    Kind::Did,
                    format!(
                        "Replied in {} to message {}: {content}",
                        place(&field(&message, "channel_id")),
                        field(&message, "id")
                    ),
                );
                Ok(())
            })?,
        )?;
        let (lines, allowed) = (self.lines.clone(), perms.clone());
        api.set(
            "react",
            lua.create_function(move |_, (message, emoji): (Table, String)| {
                needs(&allowed, "send")?;
                push(
                    &lines,
                    Kind::Did,
                    format!("Reacted {emoji} to message {}", field(&message, "id")),
                );
                Ok(())
            })?,
        )?;

        for (key, repeat) in [("after", false), ("every", true)] {
            let (timers, lines) = (self.timers.clone(), self.lines.clone());
            api.set(
                key,
                lua.create_function(move |lua, (seconds, function): (f64, Function)| {
                    let seconds = if repeat {
                        seconds.max(1.0)
                    } else {
                        seconds.max(0.0)
                    };
                    if lock(&timers).len() >= TIMERS {
                        push(
                            &lines,
                            Kind::Error,
                            format!("a timer left out: more than {TIMERS} at once"),
                        );
                        return Ok(());
                    }
                    let function = lua.create_registry_value(function)?;
                    push(
                        &lines,
                        Kind::Did,
                        if repeat {
                            format!("Timer every {seconds} s")
                        } else {
                            format!("Timer after {seconds} s")
                        },
                    );
                    lock(&timers).push((function, seconds, repeat));
                    Ok(())
                })?,
            )?;
        }

        // What it keeps, here only while the playground runs it.
        let store: Arc<Mutex<BTreeMap<String, Value>>> = Arc::default();
        let storage = lua.create_table()?;
        let held = store.clone();
        storage.set(
            "get",
            lua.create_function(move |lua, key: String| {
                // Nothing kept is nil, as for a real plug-in: Null's own value
                // would count as true.
                match lock(&held).get(&key) {
                    Some(value) => lua.to_value(value),
                    None => Ok(LuaValue::Nil),
                }
            })?,
        )?;
        let (held, lines) = (store, self.lines.clone());
        storage.set(
            "set",
            lua.create_function(move |lua, (key, value): (String, LuaValue)| {
                let value: Value = if value.is_nil() {
                    Value::Null
                } else {
                    // As a real plug-in's: a deep enough table would end
                    // BACKCORD.
                    fits(&value, STORE_DEPTH, &mut { STORE })?;
                    lua.from_value(value)?
                };
                let said = format!("Stored {key} = {value}");
                let mut map = lock(&held);
                if value.is_null() {
                    map.remove(&key);
                } else {
                    let before = map.insert(key.clone(), value);
                    let bytes = serde_json::to_vec(&*map).map_err(mlua::Error::external)?;
                    if bytes.len() > STORE {
                        match before {
                            Some(before) => map.insert(key, before),
                            None => map.remove(&key),
                        };
                        return Err(mlua::Error::runtime("backcord.store is full"));
                    }
                }
                push(&lines, Kind::Did, said);
                Ok(())
            })?,
        )?;
        api.set("store", storage)?;

        if perms.iter().any(|word| word == "full_access") {
            self.full_access(&api)?;
        } else {
            lua.globals().set("require", LuaValue::Nil)?;
        }
        lua.globals().set("backcord", api)?;
        Ok(())
    }

    /// Full Access's files, programs and internet, which the playground
    /// only writes down: reads find nothing, programs and requests answer
    /// empty.
    fn full_access(&self, api: &Table) -> mlua::Result<()> {
        let lua = &self.lua;
        let fs = lua.create_table()?;
        let lines = self.lines.clone();
        fs.set(
            "read",
            lua.create_function(move |_, path: String| {
                push(&lines, Kind::Did, format!("Would read the file {path}"));
                Ok(None::<String>)
            })?,
        )?;
        let lines = self.lines.clone();
        fs.set(
            "write",
            lua.create_function(move |_, (path, text): (String, String)| {
                push(
                    &lines,
                    Kind::Did,
                    format!("Would write {} bytes to {path}", text.len()),
                );
                Ok(())
            })?,
        )?;
        let lines = self.lines.clone();
        fs.set(
            "list",
            lua.create_function(move |_, path: String| {
                push(&lines, Kind::Did, format!("Would list the folder {path}"));
                Ok(Vec::<String>::new())
            })?,
        )?;
        fs.set("exists", lua.create_function(|_, _: String| Ok(false))?)?;
        api.set("fs", fs)?;

        let lines = self.lines.clone();
        api.set(
            "run",
            lua.create_function(move |lua, (program, args): (String, Option<Vec<String>>)| {
                let args = args.unwrap_or_default().join(" ");
                push(&lines, Kind::Did, format!("Would run {program} {args}"));
                let answer = lua.create_table()?;
                answer.set("code", 0)?;
                answer.set("stdout", "")?;
                answer.set("stderr", "")?;
                Ok(answer)
            })?,
        )?;

        let http = lua.create_table()?;
        let lines = self.lines.clone();
        http.set(
            "request",
            lua.create_function(move |lua, options: Table| {
                let method = options
                    .get::<Option<String>>("method")?
                    .unwrap_or_else(|| "GET".into());
                let url: String = options.get("url")?;
                push(&lines, Kind::Did, format!("Would {method} {url}"));
                let table = lua.create_table()?;
                table.set("status", 200)?;
                table.set("body", "")?;
                Ok(table)
            })?,
        )?;
        let lines = self.lines.clone();
        http.set(
            "get",
            lua.create_function(move |_, url: String| {
                push(&lines, Kind::Did, format!("Would GET {url}"));
                Ok(Some(String::new()))
            })?,
        )?;
        api.set("http", http)?;
        Ok(())
    }

    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|own| own == permission)
    }

    /// Runs `call` with the clock on; its error goes to the console.
    fn guarded(&self, call: impl FnOnce(&Lua) -> mlua::Result<()>) {
        *lock(&self.deadline) = Some(Instant::now() + CALL_LIMIT);
        let done = call(&self.lua);
        *lock(&self.deadline) = None;
        if let Err(error) = done {
            push(&self.lines, Kind::Error, format!("error: {error}"));
        }
    }

    /// Whether a press that began at `since` has taken all its time; says so.
    fn spent(&self, since: Instant) -> bool {
        let spent = since.elapsed() >= PRESS_LIMIT;
        if spent {
            push(
                &self.lines,
                Kind::Error,
                "stopped here: together they took too long",
            );
        }
        spent
    }

    fn handlers(&self, event: &str) -> Vec<Function> {
        self.lua
            .named_registry_value::<Table>("backcord_handlers")
            .ok()
            .and_then(|handlers| handlers.get::<Option<Table>>(event).ok().flatten())
            .map(|list| list.sequence_values::<Function>().flatten().collect())
            .unwrap_or_default()
    }

    /// The events it listens to.
    pub fn listening(&self) -> Vec<String> {
        let Ok(handlers) = self.lua.named_registry_value::<Table>("backcord_handlers") else {
            return Vec::new();
        };
        let mut events: Vec<String> = handlers
            .pairs::<String, LuaValue>()
            .flatten()
            .map(|(event, _)| event)
            .collect();
        events.sort();
        events
    }

    /// Its commands, with what they do.
    pub fn commands(&self) -> Vec<(String, String)> {
        lock(&self.commands).clone()
    }

    /// The fake event `fake`'s payload, as Discord's gateway shapes it:
    /// `content` written by the fake friend, or by this account.
    pub fn payload(&mut self, fake: Fake, content: &str, mine: bool) -> Value {
        self.made += 1;
        let id = format!("4000000000000{:05}", self.made);
        let author = if mine {
            json!({"id": ME, "username": "you", "global_name": "You", "bot": false})
        } else {
            json!({"id": FRIEND, "username": "ann", "global_name": "Ann", "bot": false})
        };
        let user = if mine { ME } else { FRIEND };
        match fake {
            Fake::Message | Fake::Edit => json!({
                "id": id,
                "channel_id": CHANNEL,
                "guild_id": GUILD,
                "content": content,
                "author": author,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "mentions": [],
                "attachments": [],
                "embeds": [],
            }),
            Fake::Delete => json!({"id": id, "channel_id": CHANNEL, "guild_id": GUILD}),
            Fake::Reaction => json!({
                "user_id": user,
                "message_id": id,
                "channel_id": CHANNEL,
                "guild_id": GUILD,
                "emoji": {"id": null, "name": if content.is_empty() { "👍" } else { content }},
            }),
            Fake::Typing => json!({
                "user_id": user,
                "channel_id": CHANNEL,
                "guild_id": GUILD,
                "timestamp": chrono::Utc::now().timestamp(),
            }),
            Fake::Voice => json!({
                "user_id": user,
                "guild_id": GUILD,
                "channel_id": "200000000000000005",
                "self_mute": false,
                "self_deaf": false,
            }),
        }
    }

    /// Sends the plug-in the fake event `fake`, as a real one would reach
    /// it: its Luau event with Read, the raw one with Gateway.
    pub fn feed(&mut self, fake: Fake, content: &str, mine: bool) {
        let data = self.payload(fake, content, mine);
        push(
            &self.lines,
            Kind::Note,
            match fake {
                Fake::Message | Fake::Edit if !content.is_empty() => {
                    format!("→ {} \"{content}\"", fake.gateway())
                }
                _ => format!("→ {}", fake.gateway()),
            },
        );
        let options = mlua::SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false);
        let mut heard = false;
        let since = Instant::now();
        if self.has("read") {
            for handler in self.handlers(fake.event()) {
                if heard && self.spent(since) {
                    return;
                }
                heard = true;
                self.guarded(|lua| handler.call::<()>(lua.to_value_with(&data, options)?));
            }
        }
        if self.has("gateway") {
            for handler in self.handlers("gateway") {
                if heard && self.spent(since) {
                    return;
                }
                heard = true;
                self.guarded(|lua| {
                    handler.call::<()>((fake.gateway(), lua.to_value_with(&data, options)?))
                });
            }
        }
        if !heard {
            push(&self.lines, Kind::Note, "(nothing listens to it)");
        }
    }

    /// Runs a command written as `/name args` in the fake channel.
    pub fn command(&mut self, written: &str) {
        let written = written.trim().trim_start_matches('/');
        let (name, args) = written
            .split_once(char::is_whitespace)
            .unwrap_or((written, ""));
        let args = args.trim().to_owned();
        push(&self.lines, Kind::Note, format!("→ /{name} {args}"));
        let function = self
            .lua
            .named_registry_value::<Table>("backcord_commands")
            .ok()
            .and_then(|commands| commands.get::<Option<Function>>(name).ok().flatten());
        let Some(function) = function else {
            push(&self.lines, Kind::Error, format!("no command /{name}"));
            return;
        };
        let (allowed, lines) = (self.permissions.clone(), self.lines.clone());
        self.guarded(|lua| {
            let context = lua.create_table()?;
            context.set("channel_id", CHANNEL)?;
            context.set("guild_id", GUILD)?;
            context.set("args", args.as_str())?;
            let words: Vec<&str> = args.split_whitespace().collect();
            context.set("words", words)?;
            context.set(
                "reply",
                lua.create_function(move |_, content: String| {
                    needs(&allowed, "send")?;
                    push(&lines, Kind::Did, format!("Sent to #playground: {content}"));
                    Ok(())
                })?,
            )?;
            function.call::<()>((args.as_str(), context))
        });
    }

    /// Runs every timer once, as if its time had come: `after`'s go,
    /// `every`'s stay.
    pub fn fire_timers(&mut self) {
        let timers = std::mem::take(&mut *lock(&self.timers));
        if timers.is_empty() {
            push(&self.lines, Kind::Note, "(no timers)");
        }
        let mut kept = Vec::new();
        let (since, mut spent) = (Instant::now(), false);
        for (at, (key, seconds, repeat)) in timers.into_iter().enumerate() {
            spent = spent || (at > 0 && self.spent(since));
            if spent {
                kept.push((key, seconds, repeat));
                continue;
            }
            push(&self.lines, Kind::Note, format!("→ timer ({seconds} s)"));
            if let Ok(function) = self.lua.registry_value::<Function>(&key) {
                self.guarded(|_| function.call::<()>(()));
            }
            if repeat {
                kept.push((key, seconds, repeat));
            }
        }
        // Those it set while running, after those kept.
        let mut timers = lock(&self.timers);
        kept.append(&mut timers);
        kept.truncate(TIMERS);
        *timers = kept;
    }

    /// The timers waiting.
    pub fn timers(&self) -> usize {
        lock(&self.timers).len()
    }

    /// The console's lines since last asked.
    pub fn take_lines(&mut self) -> Vec<Line> {
        std::mem::take(&mut *lock(&self.lines))
    }
}

/// `plugin.toml` for a plug-in called `name` asking for `permissions`.
pub fn manifest(name: &str, permissions: &[String]) -> String {
    let name = name.replace(['"', '\\', '\n', '\r'], "");
    let permissions: Vec<String> = permissions
        .iter()
        .filter(|word| PERMISSIONS.contains(&word.as_str()))
        .map(|word| format!("\"{word}\""))
        .collect();
    format!(
        "name = \"{name}\"\nauthor = \"\"\nversion = \"0.1.0\"\ndescription = \"Made in Plugin Playground\"\napi = {}\npermissions = [{}]\n",
        crate::plugins::API,
        permissions.join(", ")
    )
}

/// Writes the plug-in into `folder`: its `plugin.toml` and `main.lua`.
pub fn write(folder: &Path, name: &str, permissions: &[String], code: &str) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    std::fs::write(folder.join("plugin.toml"), manifest(name, permissions))
        .map_err(|error| error.to_string())?;
    std::fs::write(folder.join("main.lua"), code).map_err(|error| error.to_string())
}

/// Installs the plug-in as Plugins' Install does, off until turned on: its
/// id.
pub fn install(name: &str, permissions: &[String], code: &str) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("Give the plug-in a name.".into());
    }
    let staging = tempfile::tempdir().map_err(|error| error.to_string())?;
    let folder = staging.path().join("plugin");
    write(&folder, name.trim(), permissions, code)?;
    crate::plugins::install(&folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn texts(sandbox: &mut Sandbox) -> Vec<String> {
        sandbox
            .take_lines()
            .into_iter()
            .map(|line| line.text)
            .collect()
    }

    #[test]
    fn the_example_answers_ping_and_its_command() {
        let mut sandbox = Sandbox::start(EXAMPLE, &perms(&["read", "send"])).expect("it runs");
        let first = texts(&mut sandbox);
        assert!(first.iter().any(|line| line == "loaded"), "{first:?}");
        assert!(first.iter().any(|line| line == "Command /hello added"));
        assert_eq!(sandbox.listening(), vec!["message".to_owned()]);
        sandbox.feed(Fake::Message, "!ping", false);
        let lines = texts(&mut sandbox);
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("Replied in #playground") && line.ends_with(": pong")),
            "{lines:?}"
        );
        sandbox.command("/hello Bob");
        let lines = texts(&mut sandbox);
        assert!(lines.contains(&"Sent to #playground: Hello, Bob!".to_owned()));
    }

    #[test]
    fn permissions_hold_as_for_a_real_plugin() {
        // No Read: listening to messages is an error at load.
        let error = Sandbox::start(EXAMPLE, &[]).err().expect("refused");
        assert!(error.contains("\"read\" permission"), "{error}");
        // Read without Send: the reply is refused, in the console.
        let mut sandbox = Sandbox::start(EXAMPLE, &perms(&["read"])).expect("it runs");
        sandbox.take_lines();
        sandbox.feed(Fake::Message, "!ping", false);
        let lines = sandbox.take_lines();
        assert!(
            lines
                .iter()
                .any(|line| line.kind == Kind::Error && line.text.contains("\"send\"")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_loop_is_stopped_and_nothing_leaves_the_sandbox() {
        let looping = "backcord.command('spin', 'x', function() while true do end end)";
        let mut sandbox = Sandbox::start(looping, &[]).expect("it loads");
        sandbox.command("/spin");
        let lines = sandbox.take_lines();
        assert!(
            lines.iter().any(|line| line.text.contains("took too long")),
            "{lines:?}"
        );
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("written.txt");
        let code = format!(
            "backcord.fs.write({path:?}, 'hi') print(backcord.fs.read({path:?})) print(backcord.http.get('https://example.com'))"
        );
        let mut sandbox = Sandbox::start(&code, &perms(&["full_access"])).expect("it runs");
        assert!(!path.exists(), "no file was written");
        let lines = texts(&mut sandbox);
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("Would write 2 bytes"))
        );
        assert!(lines.contains(&"nil".to_owned()));
        assert!(
            lines
                .iter()
                .any(|line| line == "Would GET https://example.com")
        );
        // Without Full Access there's no fs at all.
        assert!(Sandbox::start("backcord.fs.read('x')", &[]).is_err());
    }

    /// Pasted code ended BACKCORD with a deep table, and filled the
    /// computer's memory with long lines.
    #[test]
    fn what_it_keeps_and_says_is_bounded_as_a_real_plugins() {
        let code = r#"
            local deep = {}
            for _ = 1, 100000 do deep = {deep} end
            assert(not pcall(backcord.store.set, "deep", deep))
            assert(not pcall(backcord.store.set, "big", string.rep("x", 17 * 1024 * 1024)))
            assert(backcord.store.get("deep") == nil)
            backcord.store.set("kept", {a = {1, 2}})
            assert(backcord.store.get("kept").a[2] == 2)
            print(string.rep("é", 1000000))
        "#;
        let mut sandbox = Sandbox::start(code, &[]).expect("it runs");
        let lines = texts(&mut sandbox);
        assert!(lines.iter().any(|line| line.starts_with("Stored kept")));
        let longest = lines.iter().map(|line| line.chars().count()).max();
        assert_eq!(longest, Some(LINE));
    }

    #[test]
    fn timers_fire_on_demand_and_every_stays() {
        let code = "backcord.after(5, function() print('once') end) backcord.every(60, function() print('again') end)";
        let mut sandbox = Sandbox::start(code, &[]).expect("it runs");
        assert_eq!(sandbox.timers(), 2);
        sandbox.take_lines();
        sandbox.fire_timers();
        let lines = texts(&mut sandbox);
        assert!(lines.contains(&"once".to_owned()) && lines.contains(&"again".to_owned()));
        assert_eq!(sandbox.timers(), 1);
    }

    /// Its calls run on the window's thread: many slow timers together can't
    /// hold it, and those left keep waiting.
    #[test]
    fn many_slow_timers_do_not_hold_the_window() {
        let code = "for _ = 1, 1005 do backcord.every(1, function() while true do end end) end";
        let mut sandbox = Sandbox::start(code, &perms(&[])).expect("it runs");
        assert_eq!(sandbox.timers(), TIMERS);
        let since = Instant::now();
        sandbox.fire_timers();
        assert!(since.elapsed() < PRESS_LIMIT * 5);
        assert_eq!(sandbox.timers(), TIMERS);
    }

    #[test]
    fn gateway_hears_raw_events_and_the_manifest_reads() {
        let code = "backcord.on('gateway', function(name, data) print(name, data.emoji.name) end)";
        let mut sandbox = Sandbox::start(code, &perms(&["gateway"])).expect("it runs");
        sandbox.feed(Fake::Reaction, "🔥", false);
        let lines = texts(&mut sandbox);
        assert!(
            lines.contains(&"MESSAGE_REACTION_ADD 🔥".to_owned()),
            "{lines:?}"
        );
        let manifest = manifest("My \"Bot\"", &perms(&["read", "bogus", "send"]));
        let parsed: crate::plugins::Manifest = toml::from_str(&manifest).expect("valid toml");
        assert_eq!(parsed.name, "My Bot");
        assert_eq!(
            parsed.permissions,
            vec!["read".to_owned(), "send".to_owned()]
        );
        assert_eq!(parsed.api, crate::plugins::API);
    }
}
