//! Scriptable Mode (`outside_window`): `backcord cli ...` runs one command against
//! Discord with the saved session, prints JSON (or JSON Lines) on standard
//! output and ends with an exit code a script or cron job can test. It
//! opens no window and no gateway: reading and watching go through
//! Discord's HTTP API as the window's own requests do. Off unless turned
//! on, in Plugins or with `backcord cli enable cli`.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use backcord_discord::{
    api::{Api, DiscordError, Span},
    outside_window_rest::{self, dm_name, line, oldest_first},
};
use serde_json::{Value, json};

use crate::{app_lock_file, outside_window_prefs, runtime::BackgroundRuntime};

/// The first argument that starts it.
pub const COMMAND: &str = "cli";

/// Exit codes.
pub const OK: i32 = 0;
/// Discord refused or couldn't be reached.
pub const FAILED: i32 = 1;
/// The command line wasn't understood.
pub const USAGE: i32 = 2;
/// Scriptable Mode is off.
pub const OFF: i32 = 3;
/// No Discord account is linked.
pub const NOT_LINKED: i32 = 4;
/// The channel or server isn't there, or this account can't see it.
pub const NOT_FOUND: i32 = 5;
/// App Lock is on.
pub const LOCKED: i32 = 6;

/// What `backcord cli help` prints.
pub const HELP: &str = "backcord cli COMMAND [OPTIONS] [--data-dir PATH]
Scriptable Mode: one command with the saved session, JSON on standard output.

  status                    whether it's on, and the account linked
  whoami                    the account, as JSON
  guilds                    the servers (id, name)
  dms                       the DMs and group DMs (id, name, recipients)
  channels GUILD            a server's channels
  read CHANNEL              the newest messages, oldest first
       [--limit N] [--before ID]
  send CHANNEL [TEXT | -]   sends TEXT, or standard input with -
       [--file PATH]... [--reply ID] [--silent]
  watch CHANNEL...          new messages as they come, one JSON a line
       [--interval S] [--count N] [--since ID]   (tail is the same)
  enable NAME | disable NAME
                            turns cli, headless, irc or mirror on or off

  --jsonl prints lists one item a line; --pretty sets JSON out in lines.
Exit codes: 0 done, 1 Discord refused or was out of reach, 2 not understood,
3 Scriptable Mode is off, 4 no account linked, 5 not found or not allowed,
6 App Lock is on: only help and status run.";

/// A command line, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub command: String,
    pub words: Vec<String>,
    pub limit: Option<usize>,
    pub before: Option<String>,
    pub since: Option<String>,
    pub reply: Option<String>,
    pub files: Vec<PathBuf>,
    pub interval: Option<u64>,
    pub count: Option<usize>,
    pub data_dir: Option<PathBuf>,
    pub silent: bool,
    pub jsonl: bool,
    pub pretty: bool,
}

/// Reads the words after `cli`.
/// The commands it knows; any other word is refused before the session is
/// read.
const COMMANDS: [&str; 13] = [
    "help", "--help", "-h", "enable", "disable", "status", "whoami", "guilds", "dms", "channels",
    "read", "send", "watch",
];

pub fn parse(arguments: &[String]) -> Result<Asked, String> {
    let mut asked = Asked::default();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let mut value = |flag: &str| {
            words
                .next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match word.as_str() {
            "--limit" => {
                asked.limit = Some(
                    value("--limit")?
                        .parse()
                        .map_err(|_| "--limit takes a number")?,
                );
            }
            "--interval" => {
                asked.interval = Some(
                    value("--interval")?
                        .parse()
                        .map_err(|_| "--interval takes seconds")?,
                );
            }
            "--count" => {
                asked.count = Some(
                    value("--count")?
                        .parse()
                        .map_err(|_| "--count takes a number")?,
                );
            }
            "--before" => asked.before = Some(value("--before")?),
            "--since" => asked.since = Some(value("--since")?),
            "--reply" => asked.reply = Some(value("--reply")?),
            "--file" => asked.files.push(value("--file")?.into()),
            "--data-dir" => asked.data_dir = Some(value("--data-dir")?.into()),
            "--silent" => asked.silent = true,
            "--jsonl" => asked.jsonl = true,
            "--pretty" => asked.pretty = true,
            "-" => asked.words.push(word.clone()),
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ if asked.command.is_empty() => asked.command.clone_from(word),
            _ => asked.words.push(word.clone()),
        }
    }
    if asked.command.is_empty() {
        asked.command = "help".into();
    }
    if asked.command == "tail" {
        asked.command = "watch".into();
    }
    if !COMMANDS.contains(&asked.command.as_str()) {
        return Err(format!("unknown command {}", asked.command));
    }
    Ok(asked)
}

/// What a command printed and how it ended, before it reaches the
/// terminal: kept apart so the tests read it.
#[derive(Debug, Default)]
pub struct Output {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// Runs `backcord cli` with the words after `cli`; its exit code.
pub fn run(runtime: &BackgroundRuntime, arguments: &[String]) -> i32 {
    let asked = match parse(arguments) {
        Ok(asked) => asked,
        Err(error) => {
            eprintln!("{error}\n\n{HELP}");
            return USAGE;
        }
    };
    let root = match asked.data_dir.clone() {
        Some(root) => root,
        None => match crate::default_directory() {
            Ok(root) => root,
            Err(error) => {
                eprintln!("{error:#}");
                return FAILED;
            }
        },
    };
    let code = runtime.block_on(run_in(&root, &asked, &mut Printer::Terminal));
    // VLESS Tunnel's Xray, started for this command.
    crate::vless_tunnel::stop();
    code
}

/// Where the lines go.
pub enum Printer {
    Terminal,
    Kept(Output),
}

impl Printer {
    /// Prints a line; whether anyone still reads them.
    fn out(&mut self, line: &str) -> bool {
        match self {
            Printer::Terminal => {
                let mut stdout = std::io::stdout().lock();
                writeln!(stdout, "{line}")
                    .and_then(|()| stdout.flush())
                    .is_ok()
            }
            Printer::Kept(output) => {
                output.out.extend_from_slice(line.as_bytes());
                output.out.push(b'\n');
                true
            }
        }
    }

    fn err(&mut self, line: &str) {
        match self {
            Printer::Terminal => eprintln!("{line}"),
            Printer::Kept(output) => {
                output.err.extend_from_slice(line.as_bytes());
                output.err.push(b'\n');
            }
        }
    }
}

fn written(value: &Value, pretty: bool) -> String {
    if pretty {
        serde_json::to_string_pretty(value).unwrap_or_default()
    } else {
        value.to_string()
    }
}

/// Prints a list: one JSON array, or a line each with `--jsonl`.
fn print_list(printer: &mut Printer, asked: &Asked, items: Vec<Value>) {
    if asked.jsonl {
        for item in &items {
            printer.out(&item.to_string());
        }
    } else {
        printer.out(&written(&Value::Array(items), asked.pretty));
    }
}

/// The exit code an error from Discord stands for.
pub fn code_for(error: &anyhow::Error) -> i32 {
    if error
        .downcast_ref::<backcord_discord::token::NotLinked>()
        .is_some()
    {
        return NOT_LINKED;
    }
    match error
        .downcast_ref::<DiscordError>()
        .map(|refusal| refusal.code)
    {
        // Unknown channel, guild, message; missing access or permissions.
        Some(10003 | 10004 | 10008 | 50001 | 50013) => NOT_FOUND,
        _ => FAILED,
    }
}

/// Runs a command read from the command line, printing to `printer`.
pub async fn run_in(root: &Path, asked: &Asked, printer: &mut Printer) -> i32 {
    // What reads or uses the account, or lets something else, waits for App
    // Lock to be off.
    if !matches!(asked.command.as_str(), "help" | "--help" | "-h" | "status")
        && app_lock_file::in_force(root, &app_lock_file::usual_over(root)).is_some()
    {
        printer.err(app_lock_file::REFUSED);
        return LOCKED;
    }
    let prefs = outside_window_prefs::read(root);
    match asked.command.as_str() {
        "help" | "--help" | "-h" => {
            printer.out(HELP);
            return OK;
        }
        "enable" | "disable" => return switch(root, asked, printer),
        "status" => {
            let linked = backcord_discord::token::load().is_ok();
            let switches: serde_json::Map<String, Value> = outside_window_prefs::SWITCHES
                .iter()
                .map(|(name, key)| ((*name).to_owned(), prefs.is_on(key).into()))
                .collect();
            printer.out(&written(
                &json!({"on": switches, "linked": linked, "data_dir": root}),
                asked.pretty,
            ));
            return OK;
        }
        _ => {}
    }
    if !prefs.is_on(outside_window_prefs::CLI) {
        printer.err("Scriptable Mode is off: turn it on in Settings → Plugins, or run backcord cli enable cli.");
        return OFF;
    }
    let layout = outside_window_prefs::layout(root);
    if let Err(why) = outside_window_prefs::connect(root, &layout) {
        printer.err(&why);
        return FAILED;
    }
    outside_window_prefs::keep_files_private(&layout);
    crate::security::know_secret_chats(root, &layout);
    let api = match backcord_discord::token::load().and_then(Api::new) {
        Ok(api) => api,
        Err(error) => {
            printer.err(&format!("{error:#}"));
            return code_for(&error);
        }
    };
    match command(&api, asked, printer).await {
        Ok(()) => OK,
        Err(Problem::Usage(why)) => {
            printer.err(&format!("{why}\n\n{HELP}"));
            USAGE
        }
        Err(Problem::Discord(error)) => {
            printer.err(&written(&json!({"error": format!("{error:#}")}), false));
            code_for(&error)
        }
    }
}

enum Problem {
    Usage(String),
    Discord(anyhow::Error),
}

impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Problem::Discord(error)
    }
}

fn switch(root: &Path, asked: &Asked, printer: &mut Printer) -> i32 {
    let on = asked.command == "enable";
    let Some((name, key)) = asked.words.first().and_then(|word| {
        outside_window_prefs::SWITCHES
            .iter()
            .find(|(name, _)| name == word)
            .copied()
    }) else {
        printer.err("name one of cli, headless, irc, mirror");
        return USAGE;
    };
    match outside_window_prefs::set_on(root, key, on) {
        Ok(()) => {
            let mut said = json!({ name: on });
            // IRC Bridge listens only with a password: a client needs it.
            if on && key == outside_window_prefs::IRC {
                said["password"] = json!(
                    outside_window_prefs::read(root).text(outside_window_prefs::IRC_PASSWORD)
                );
            }
            printer.out(&said.to_string());
            OK
        }
        Err(error) => {
            printer.err(&format!("could not write layout.json: {error}"));
            FAILED
        }
    }
}

/// The channel id among the words, or why there's none.
fn channel_word(asked: &Asked, index: usize) -> Result<String, Problem> {
    asked
        .words
        .get(index)
        .filter(|word| outside_window_rest::is_snowflake(word))
        .cloned()
        .ok_or_else(|| Problem::Usage(format!("{} needs a channel id", asked.command)))
}

async fn command(api: &Api, asked: &Asked, printer: &mut Printer) -> Result<(), Problem> {
    match asked.command.as_str() {
        "whoami" => {
            let me = api.current_user().await?;
            let me = json!({
                "id": me["id"], "username": me["username"],
                "name": outside_window_rest::person_name(&me), "bot": me["bot"].as_bool().unwrap_or(false),
            });
            printer.out(&written(&me, asked.pretty));
        }
        "guilds" => {
            let guilds = api.outside_window_guilds().await?;
            let items = guilds
                .iter()
                .map(|guild| json!({"id": guild["id"], "name": guild["name"], "owner": guild["owner"]}))
                .collect();
            print_list(printer, asked, items);
        }
        "dms" => {
            let dms = api.outside_window_dms().await?;
            let items = dms
                .iter()
                .map(|channel| {
                    let people: Vec<Value> = channel["recipients"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|person| json!({"id": person["id"], "username": person["username"]}))
                        .collect();
                    json!({
                        "id": channel["id"], "name": dm_name(channel),
                        "group": channel["type"].as_u64() == Some(3),
                        "last_message_id": channel["last_message_id"],
                        "recipients": people,
                    })
                })
                .collect();
            print_list(printer, asked, items);
        }
        "channels" => {
            let guild = asked
                .words
                .first()
                .filter(|word| outside_window_rest::is_snowflake(word))
                .ok_or_else(|| Problem::Usage("channels needs a server id".into()))?;
            let channels = api.guild_channels(guild).await?;
            let items = channels
                .as_array()
                .into_iter()
                .flatten()
                .map(|channel| {
                    json!({
                        "id": channel["id"], "name": channel["name"], "type": channel["type"],
                        "parent_id": channel["parent_id"], "position": channel["position"],
                        "topic": channel["topic"],
                    })
                })
                .collect();
            print_list(printer, asked, items);
        }
        "read" => {
            let channel = channel_word(asked, 0)?;
            let limit = asked.limit.unwrap_or(50).clamp(1, 100);
            let messages = api
                .messages_before(&channel, asked.before.as_deref(), limit)
                .await?;
            let items = oldest_first(messages).iter().map(line).collect();
            print_list(printer, asked, items);
        }
        "send" => {
            let channel = channel_word(asked, 0)?;
            let text = match asked.words.get(1).map(String::as_str) {
                Some("-") => {
                    let mut text = String::new();
                    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                        .map_err(|error| Problem::Usage(format!("standard input: {error}")))?;
                    text
                }
                Some(_) => asked.words[1..].join(" "),
                None => String::new(),
            };
            let mut files = Vec::new();
            for path in &asked.files {
                let data = std::fs::read(path)
                    .with_context(|| format!("could not read {}", path.display()))
                    .map_err(|error| Problem::Usage(format!("{error:#}")))?;
                let name = path
                    .file_name()
                    .map_or("file".into(), |name| name.to_string_lossy().into_owned());
                files.push(
                    crate::security::private_file(&name, data)
                        .map_err(|why| Problem::Discord(anyhow::Error::msg(why)))?,
                );
            }
            if text.trim().is_empty() && files.is_empty() {
                return Err(Problem::Usage("send needs text, - or --file".into()));
            }
            if !text.trim().is_empty()
                && let Some(why) = crate::security::clear_refusal(&channel)
            {
                return Err(Problem::Discord(anyhow::Error::msg(why)));
            }
            let sent = api
                .outside_window_send(&channel, &text, files, asked.reply.as_deref(), asked.silent)
                .await?;
            let items = sent.iter().map(line).collect();
            print_list(printer, asked, items);
        }
        "watch" => watch(api, asked, printer).await?,
        other => return Err(Problem::Usage(format!("unknown command {other}"))),
    }
    Ok(())
}

/// The least time between two looks at a channel.
const LEAST_INTERVAL: u64 = 2;

/// Prints each channel's new messages as they come, a JSON line each,
/// looking every `--interval` seconds, until `--count` were printed.
async fn watch(api: &Api, asked: &Asked, printer: &mut Printer) -> Result<(), Problem> {
    let channels: Vec<String> = asked.words.clone();
    if channels.is_empty()
        || !channels
            .iter()
            .all(|word| outside_window_rest::is_snowflake(word))
    {
        return Err(Problem::Usage("watch needs one or more channel ids".into()));
    }
    let interval = Duration::from_secs(asked.interval.unwrap_or(5).max(LEAST_INTERVAL));
    // Where each channel was: --since, or its newest message now.
    let mut last: Vec<Option<String>> = Vec::new();
    for channel in &channels {
        let newest = match &asked.since {
            Some(since) => Some(since.clone()),
            None => api
                .messages_before(channel, None, 1)
                .await?
                .first()
                .and_then(|message| message["id"].as_str().map(str::to_owned)),
        };
        last.push(newest);
    }
    let mut printed = 0usize;
    loop {
        for (channel, last) in channels.iter().zip(last.iter_mut()) {
            let span = match last.as_deref() {
                Some(id) => Span::After(id),
                None => Span::Latest,
            };
            let messages = match api.messages(channel, span).await {
                Ok(messages) => messages,
                Err(error) if code_for(&error) == NOT_FOUND => return Err(error.into()),
                Err(error) => {
                    printer.err(
                        &json!({"error": format!("{error:#}"), "channel_id": channel}).to_string(),
                    );
                    continue;
                }
            };
            for message in oldest_first(messages) {
                let Some(id) = message["id"].as_str() else {
                    continue;
                };
                if last
                    .as_deref()
                    .is_some_and(|seen| outside_window_rest::id_order(id, seen).is_le())
                {
                    continue;
                }
                *last = Some(id.to_owned());
                // `watch ... | head -1`: once nobody reads, it ends.
                if !printer.out(&line(&message).to_string()) {
                    return Ok(());
                }
                printed += 1;
                if asked.count.is_some_and(|count| printed >= count) {
                    return Ok(());
                }
            }
        }
        tokio::time::sleep(interval).await;
    }
}

/// Words written as one, for the tests.
#[cfg(test)]
fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    fn not_linked() -> anyhow::Error {
        anyhow!(backcord_discord::token::NotLinked)
    }

    #[test]
    fn commands_and_options_are_read() {
        let asked = parse(&words("read 123 --limit 20 --jsonl --data-dir /tmp/x")).expect("read");
        assert_eq!(asked.command, "read");
        assert_eq!(asked.words, ["123"]);
        assert_eq!(asked.limit, Some(20));
        assert!(asked.jsonl);
        assert_eq!(asked.data_dir.as_deref(), Some(Path::new("/tmp/x")));
        let asked = parse(&words("send 5 hello there --silent --file a.png")).expect("send");
        assert_eq!(asked.words, ["5", "hello", "there"]);
        assert!(asked.silent);
        assert_eq!(asked.files, [PathBuf::from("a.png")]);
        assert_eq!(parse(&words("tail 1 2")).expect("tail").command, "watch");
        assert_eq!(parse(&[]).expect("nothing").command, "help");
        assert!(parse(&words("read 1 --limit many")).is_err());
        assert!(parse(&words("read 1 --nope")).is_err());
        assert!(parse(&words("read 1 --limit")).is_err());
        assert!(parse(&words("bogus 1")).is_err(), "unknown commands");
    }

    fn kept(printer: Printer) -> (String, String) {
        match printer {
            Printer::Kept(output) => (
                String::from_utf8(output.out).expect("text"),
                String::from_utf8(output.err).expect("text"),
            ),
            Printer::Terminal => unreachable!(),
        }
    }

    #[test]
    fn off_it_does_nothing_and_says_so_with_its_code() {
        let folder = tempfile::tempdir().expect("a folder");
        let runtime = BackgroundRuntime::new().expect("a runtime");
        let mut printer = Printer::Kept(Output::default());
        let asked = parse(&words("guilds")).expect("read");
        let code = runtime.block_on(run_in(folder.path(), &asked, &mut printer));
        assert_eq!(code, OFF);
        let (out, err) = kept(printer);
        assert!(out.is_empty());
        assert!(err.contains("Scriptable Mode is off"));
    }

    #[test]
    fn enable_turns_a_switch_on_and_status_tells() {
        let folder = tempfile::tempdir().expect("a folder");
        let runtime = BackgroundRuntime::new().expect("a runtime");
        let mut printer = Printer::Kept(Output::default());
        let code = runtime.block_on(run_in(
            folder.path(),
            &parse(&words("enable cli")).expect("read"),
            &mut printer,
        ));
        assert_eq!(code, OK);
        assert!(outside_window_prefs::read(folder.path()).is_on(outside_window_prefs::CLI));
        let mut printer = Printer::Kept(Output::default());
        let code = runtime.block_on(run_in(
            folder.path(),
            &parse(&words("enable nothing")).expect("read"),
            &mut printer,
        ));
        assert_eq!(code, USAGE);
        let (_, err) = kept(printer);
        assert!(err.contains("cli, headless, irc, mirror"));
    }

    /// With the window locked, `backcord cli enable cli` and then `read`
    /// used the account.
    #[test]
    fn with_app_lock_on_nothing_uses_the_account_or_turns_a_switch_on() {
        let folder = tempfile::tempdir().expect("a folder");
        let layout =
            br#"{"app_lock":true,"app_lock_password_hash":"a","mr4_on":{"script_cli":true}}"#;
        std::fs::write(folder.path().join("layout.json"), layout).expect("written");
        // An account's window is under the main one's.
        let account = folder.path().join("windows").join("7");
        std::fs::create_dir_all(&account).expect("folders");
        let runtime = BackgroundRuntime::new().expect("a runtime");
        for root in [folder.path(), account.as_path()] {
            for line in ["enable irc", "disable cli", "dms", "read 1", "send 1 hi"] {
                let mut printer = Printer::Kept(Output::default());
                let asked = parse(&words(line)).expect("read");
                let code = runtime.block_on(run_in(root, &asked, &mut printer));
                assert_eq!(code, LOCKED, "{line}");
                let (out, err) = kept(printer);
                assert!(out.is_empty() && err.contains("App Lock is on"), "{line}");
            }
        }
        let after = std::fs::read(folder.path().join("layout.json")).expect("read");
        assert_eq!(after, layout);
        let mut printer = Printer::Kept(Output::default());
        let asked = parse(&words("help")).expect("read");
        assert_eq!(
            runtime.block_on(run_in(folder.path(), &asked, &mut printer)),
            OK
        );
    }

    #[test]
    fn errors_have_their_codes() {
        assert_eq!(code_for(&not_linked()), NOT_LINKED);
        let refused = anyhow::Error::new(DiscordError {
            code: 50001,
            message: "Missing Access".into(),
        });
        assert_eq!(code_for(&refused), NOT_FOUND);
        assert_eq!(code_for(&anyhow!("timed out")), FAILED);
    }
}
