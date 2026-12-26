//! Bot Manager (Settings → Plugins, `developer_tools`): the person's own bots, run as
//! local programs from BACKCORD. Each bot is a command line, run by the
//! system's shell (`cmd /C` on Windows, `sh -c` elsewhere) in its working
//! folder with its environment added; what it prints is kept, the last
//! [`KEPT_LINES`] lines in memory and every line in a log file of its own,
//! streamed as it comes. A bot can start with BACKCORD and start again when
//! it crashes (exits with an error), waiting longer each time and giving up
//! after [`CRASHES_MAX`] crashes in [`CRASH_WINDOW`]. Stopping one stops
//! what it started too (its process tree on Windows, its process group
//! elsewhere), and every bot stops when BACKCORD closes.
//!
//! Nothing here goes over the network: a bot's environment (where its token
//! usually is) is handed to its own process only.

use std::{
    collections::{BTreeMap, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

/// The lines of a bot's output kept in memory.
pub const KEPT_LINES: usize = 300;
/// The longest line kept; the rest is cut.
const LINE_MAX: usize = 2000;
/// The most bytes read as one line.
const READ_MAX: u64 = 64 * 1024;
/// A log file past this is moved to `.old.log` and begun again.
const LOG_FILE_MAX: u64 = 2 * 1024 * 1024;
/// How long crashes count toward giving up.
pub const CRASH_WINDOW: Duration = Duration::from_secs(120);
/// The crashes in [`CRASH_WINDOW`] after which a bot isn't started again.
pub const CRASHES_MAX: usize = 5;
/// The longest wait before starting a crashed bot again.
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// How long a bot asked to stop has before it's ended by force.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// A bot as the person set it up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    /// Its name, unique among the bots.
    pub name: String,
    /// The command line, such as `node index.js` or `python bot.py`.
    pub command: String,
    /// The working folder; empty, BACKCORD's own.
    pub folder: String,
    /// `KEY=VALUE` pairs, one a line or separated by `;`.
    pub env: String,
    /// Starts when BACKCORD starts.
    pub autostart: bool,
    /// Starts again when it crashes.
    pub restart: bool,
}

/// The bots as kept in the settings file, one JSON list.
pub fn specs(kept: &str) -> Vec<Spec> {
    serde_json::from_str(kept).unwrap_or_default()
}

/// The bots to keep, as [`specs`] reads them.
pub fn kept(specs: &[Spec]) -> String {
    serde_json::to_string(specs).unwrap_or_default()
}

/// The environment's pairs. An entry that isn't `KEY=VALUE` is named by
/// its place only, never shown, since values are often tokens.
pub fn env_pairs(env: &str) -> Result<Vec<(String, String)>, String> {
    env.split(['\n', ';'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && !entry.starts_with('#'))
        .enumerate()
        .map(|(place, entry)| {
            entry
                .split_once('=')
                .map(|(key, value)| (key.trim(), value.trim()))
                .filter(|(key, _)| {
                    !key.is_empty() && !key.contains(char::is_whitespace) && !key.contains('\0')
                })
                .map(|(key, value)| (key.to_owned(), value.trim_matches('"').to_owned()))
                .ok_or_else(|| format!("environment entry {} isn't KEY=VALUE", place + 1))
        })
        .collect()
}

/// Why `spec` can't be kept beside `others` (the other bots), if it can't.
pub fn check(spec: &Spec, others: &[Spec]) -> Result<(), String> {
    let name = spec.name.trim();
    if name.is_empty() {
        return Err("a bot needs a name".to_owned());
    }
    if others
        .iter()
        .any(|other| other.name.trim().eq_ignore_ascii_case(name))
    {
        return Err("another bot has that name".to_owned());
    }
    if spec.command.trim().is_empty() {
        return Err("a bot needs a command".to_owned());
    }
    env_pairs(&spec.env).map(drop)
}

/// Text as a terminal would show it, without its colours and cursor moves
/// (ANSI escapes) or its other control characters.
pub fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => {
                // CSI: ESC [ parameters, then a final byte from @ to ~.
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                } else {
                    chars.next();
                }
            }
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The wait before the `crashes`th start again: 1, 2, 4… seconds, at most
/// [`BACKOFF_MAX`].
pub fn backoff(crashes: usize) -> Duration {
    let exponent = u32::try_from(crashes.saturating_sub(1))
        .unwrap_or(u32::MAX)
        .min(5);
    Duration::from_secs(1 << exponent).min(BACKOFF_MAX)
}

/// The log file's name for a bot: its name with only letters, digits, `-`
/// and `_`.
pub fn log_name(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    format!("bot-{slug}.log")
}

/// Where a bot is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not started, or stopped as asked.
    Stopped,
    Running {
        pid: u32,
    },
    /// Asked to stop, not yet gone.
    Stopping {
        pid: u32,
    },
    /// Ended by itself with no error.
    Exited,
    /// Ended with an error code (none for a signal); started again later
    /// when it restarts on crashes.
    Crashed {
        code: Option<i32>,
    },
    /// Crashed too often to be started again.
    GaveUp {
        code: Option<i32>,
    },
    /// Couldn't be started.
    Failed(String),
}

/// What happened to a bot as it was watched, for a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// It crashed; it starts again after `again_in`, if it restarts.
    Crashed {
        name: String,
        code: Option<i32>,
        again_in: Option<Duration>,
    },
    /// It crashed too often and isn't started again.
    GaveUp { name: String },
    /// Starting it again failed.
    Failed { name: String, error: String },
}

/// A bot's state as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub status: Status,
    /// How often it was started again after a crash, since its last start
    /// by hand.
    pub restarts: u32,
    /// How long it has run, while it runs.
    pub up: Option<Duration>,
    /// When it starts again after a crash.
    pub again_in: Option<Duration>,
}

/// A bot's output: the last lines, and its log file.
struct Log {
    lines: VecDeque<String>,
    file: Option<std::fs::File>,
    /// Where the file is, and how much it holds.
    path: Option<PathBuf>,
    size: u64,
}

impl Log {
    fn open(folder: Option<&Path>, name: &str) -> Self {
        let path = folder.and_then(|folder| {
            std::fs::create_dir_all(folder).ok()?;
            Some(folder.join(log_name(name)))
        });
        let mut log = Self {
            lines: VecDeque::new(),
            file: None,
            path,
            size: 0,
        };
        log.open_file();
        log
    }

    /// Opens the file to add to it; one past [`LOG_FILE_MAX`] is set aside
    /// first, in place of the one set aside before.
    fn open_file(&mut self) {
        self.file = None;
        let Some(path) = &self.path else {
            return;
        };
        if std::fs::metadata(path).is_ok_and(|meta| meta.len() > LOG_FILE_MAX) {
            let _ = std::fs::rename(path, path.with_extension("old.log"));
        }
        self.file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok();
        self.size = 0;
        if let Some(file) = &self.file
            && let Ok(meta) = file.metadata()
        {
            self.size = meta.len();
        }
    }

    fn push(&mut self, line: &str) {
        let mut line = plain(line);
        if line.len() > LINE_MAX {
            let mut end = LINE_MAX;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
            line.push('…');
        }
        if let Some(file) = &mut self.file {
            let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = writeln!(file, "{stamp} {line}");
            // The stamp, a space and the line's end with it.
            self.size += line.len() as u64 + 21;
            if self.size > LOG_FILE_MAX {
                self.open_file();
            }
        }
        if self.lines.len() == KEPT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One bot the manager knows.
struct Bot {
    spec: Spec,
    child: Option<Child>,
    pid: u32,
    log: Arc<Mutex<Log>>,
    status: Status,
    restarts: u32,
    crashes: VecDeque<Instant>,
    stop_asked: Option<Instant>,
    again_at: Option<Instant>,
    started: Option<Instant>,
}

impl Bot {
    fn spawn(&mut self, now: Instant) -> Result<u32, String> {
        let spawned = spawn(&self.spec);
        match spawned {
            Ok(mut child) => {
                let pid = child.id();
                if let Some(out) = child.stdout.take() {
                    read_into(out, Arc::clone(&self.log));
                }
                if let Some(err) = child.stderr.take() {
                    read_into(err, Arc::clone(&self.log));
                }
                lock(&self.log).push(&format!("— started (process {pid})"));
                self.child = Some(child);
                self.pid = pid;
                self.status = Status::Running { pid };
                self.started = Some(now);
                self.stop_asked = None;
                self.again_at = None;
                Ok(pid)
            }
            Err(error) => {
                lock(&self.log).push(&format!("— couldn't start: {error}"));
                self.status = Status::Failed(error.clone());
                Err(error)
            }
        }
    }

    /// Ends it at once, and waits for it to go.
    fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            signal(self.pid, true);
            let _ = child.kill();
            let _ = child.wait();
            lock(&self.log).push("— stopped");
        }
        self.again_at = None;
        self.stop_asked = None;
        self.status = Status::Stopped;
    }
}

/// The bots BACKCORD runs, by name.
#[derive(Default)]
pub struct Manager {
    bots: BTreeMap<String, Bot>,
    /// Where their log files go; none, no files.
    folder: Option<PathBuf>,
}

impl Manager {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            bots: BTreeMap::new(),
            folder,
        }
    }

    /// Where the log files go from now on.
    pub fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
    }

    /// The log file of a bot of this name.
    pub fn log_file(&self, name: &str) -> Option<PathBuf> {
        self.folder
            .as_ref()
            .map(|folder| folder.join(log_name(name)))
    }

    fn bot(&mut self, spec: &Spec) -> &mut Bot {
        let folder = self.folder.clone();
        let bot = self.bots.entry(spec.name.clone()).or_insert_with(|| Bot {
            spec: spec.clone(),
            child: None,
            pid: 0,
            log: Arc::new(Mutex::new(Log::open(folder.as_deref(), &spec.name))),
            status: Status::Stopped,
            restarts: 0,
            crashes: VecDeque::new(),
            stop_asked: None,
            again_at: None,
            started: None,
        });
        spec.clone_into(&mut bot.spec);
        bot
    }

    /// Starts a bot by hand, or as BACKCORD starts: its process's id.
    pub fn start(&mut self, spec: &Spec) -> Result<u32, String> {
        let bot = self.bot(spec);
        if bot.child.is_some() {
            return Err("it's running already".to_owned());
        }
        bot.restarts = 0;
        bot.crashes.clear();
        bot.spawn(Instant::now())
    }

    /// Ends a bot now and starts it again with `spec`.
    pub fn restart(&mut self, spec: &Spec) -> Result<u32, String> {
        self.bot(spec).kill();
        self.start(spec)
    }

    /// Asks a bot to stop; it's ended by force if it's still there after a
    /// few seconds ([`Self::poll`]). One waiting to start again doesn't.
    pub fn stop(&mut self, name: &str) {
        let Some(bot) = self.bots.get_mut(name) else {
            return;
        };
        bot.again_at = None;
        if bot.child.is_none() {
            bot.status = Status::Stopped;
            return;
        }
        if bot.stop_asked.is_none() {
            bot.stop_asked = Some(Instant::now());
            bot.status = Status::Stopping { pid: bot.pid };
            lock(&bot.log).push("— asked to stop");
            signal(bot.pid, false);
        }
    }

    /// Ends a bot and forgets it, as when it's removed or renamed.
    pub fn forget(&mut self, name: &str) {
        if let Some(mut bot) = self.bots.remove(name) {
            bot.kill();
        }
    }

    /// Ends every bot, as BACKCORD closes or Bot Manager is turned off.
    pub fn stop_all(&mut self) {
        for bot in self.bots.values_mut() {
            bot.kill();
        }
    }

    /// The setup a bot runs with from its next start, as edited.
    pub fn edited(&mut self, spec: &Spec) {
        if let Some(bot) = self.bots.get_mut(&spec.name) {
            spec.clone_into(&mut bot.spec);
        }
    }

    /// Whether a bot runs or waits to start again, so it's watched.
    pub fn busy(&self) -> bool {
        self.bots
            .values()
            .any(|bot| bot.child.is_some() || bot.again_at.is_some())
    }

    /// Whether this bot runs now.
    pub fn running(&self, name: &str) -> bool {
        self.bots.get(name).is_some_and(|bot| bot.child.is_some())
    }

    /// A bot's state at `now`.
    pub fn view(&self, name: &str, now: Instant) -> View {
        let Some(bot) = self.bots.get(name) else {
            return View {
                status: Status::Stopped,
                restarts: 0,
                up: None,
                again_in: None,
            };
        };
        View {
            status: bot.status.clone(),
            restarts: bot.restarts,
            up: bot
                .child
                .as_ref()
                .and(bot.started)
                .map(|started| now.saturating_duration_since(started)),
            again_in: bot.again_at.map(|at| at.saturating_duration_since(now)),
        }
    }

    /// A bot's last `count` lines of output, oldest first.
    pub fn lines(&self, name: &str, count: usize) -> Vec<String> {
        self.bots.get(name).map_or_else(Vec::new, |bot| {
            let log = lock(&bot.log);
            let skip = log.lines.len().saturating_sub(count);
            log.lines.iter().skip(skip).cloned().collect()
        })
    }

    /// Empties the lines kept in memory; the log file stays.
    pub fn clear_lines(&self, name: &str) {
        if let Some(bot) = self.bots.get(name) {
            lock(&bot.log).lines.clear();
        }
    }

    /// Whether [`Self::poll`] at `now` has something to do: a bot ended, one
    /// asked to stop didn't, or one's wait after a crash is over.
    pub fn needs_poll(&mut self, now: Instant) -> bool {
        self.bots.values_mut().any(|bot| match &mut bot.child {
            Some(child) => {
                !matches!(child.try_wait(), Ok(None))
                    || bot
                        .stop_asked
                        .is_some_and(|asked| now.saturating_duration_since(asked) >= STOP_GRACE)
            }
            None => bot.again_at.is_some_and(|at| now >= at),
        })
    }

    /// Watches the bots at `now`: which ended and how, ending by force
    /// those asked to stop that didn't, and starting again those whose wait
    /// after a crash is over.
    pub fn poll(&mut self, now: Instant) -> Vec<Notice> {
        let mut notices = Vec::new();
        for (name, bot) in &mut self.bots {
            let Some(child) = &mut bot.child else {
                if bot.again_at.is_some_and(|at| now >= at) {
                    bot.again_at = None;
                    match bot.spawn(now) {
                        Ok(_) => bot.restarts += 1,
                        Err(error) => notices.push(Notice::Failed {
                            name: name.clone(),
                            error,
                        }),
                    }
                }
                continue;
            };
            let code = match child.try_wait() {
                Ok(None) => {
                    if bot
                        .stop_asked
                        .is_some_and(|asked| now.saturating_duration_since(asked) >= STOP_GRACE)
                    {
                        signal(bot.pid, true);
                        let _ = child.kill();
                    }
                    continue;
                }
                Ok(Some(status)) => status.code(),
                Err(_) => None,
            };
            bot.child = None;
            bot.started = None;
            lock(&bot.log).push(&match code {
                Some(code) => format!("— ended with code {code}"),
                None => "— ended by a signal".to_owned(),
            });
            if bot.stop_asked.take().is_some() {
                bot.status = Status::Stopped;
                continue;
            }
            if code == Some(0) {
                bot.status = Status::Exited;
                continue;
            }
            bot.crashes.push_back(now);
            while bot
                .crashes
                .front()
                .is_some_and(|crash| now.saturating_duration_since(*crash) > CRASH_WINDOW)
            {
                bot.crashes.pop_front();
            }
            if bot.spec.restart && bot.crashes.len() > CRASHES_MAX {
                bot.status = Status::GaveUp { code };
                notices.push(Notice::GaveUp { name: name.clone() });
                continue;
            }
            bot.status = Status::Crashed { code };
            let again_in = bot.spec.restart.then(|| backoff(bot.crashes.len()));
            bot.again_at = again_in.map(|wait| now + wait);
            notices.push(Notice::Crashed {
                name: name.clone(),
                code,
                again_in,
            });
        }
        notices
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

/// The manager of BACKCORD's window.
static MANAGER: LazyLock<Mutex<Manager>> = LazyLock::new(Mutex::default);

/// The window's manager, to act on.
pub fn manager() -> MutexGuard<'static, Manager> {
    lock(&MANAGER)
}

/// Ends every bot the window started, as BACKCORD closes.
pub fn stop_all() {
    manager().stop_all();
}

/// The command line, as the system's shell runs it.
fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(crate::system_program::system("cmd.exe"));
        command.raw_arg(format!("/D /S /C \"{line}\""));
        // No console window of its own.
        command.creation_flags(0x0800_0000);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.arg("-c").arg(line);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Its own group, so stopping it stops what it started.
            command.process_group(0);
        }
        command
    }
}

fn spawn(spec: &Spec) -> Result<Child, String> {
    let env = env_pairs(&spec.env)?;
    let mut command = shell(spec.command.trim());
    let folder = spec.folder.trim().trim_matches('"');
    if !folder.is_empty() {
        if !Path::new(folder).is_dir() {
            return Err("its working folder doesn't exist".to_owned());
        }
        command.current_dir(folder);
    }
    command
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("couldn't start it: {error}"))
}

/// Ends a bot's process and what it started: by force when `hard` (and
/// always on Windows, whose console programs take no gentler ask).
fn signal(pid: u32, hard: bool) {
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = hard;
        let _ = Command::new(crate::system_program::system("taskkill.exe"))
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .arg(if hard { "-KILL" } else { "-TERM" })
            .arg("--")
            .arg(format!("-{pid}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Reads a pipe of a bot line by line into its log, until it closes.
fn read_into(pipe: impl Read + Send + 'static, log: Arc<Mutex<Log>>) {
    let spawned = std::thread::Builder::new()
        .name("bot output".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(pipe);
            let mut buffer = Vec::new();
            loop {
                buffer.clear();
                // One that never ends its line is taken a piece at a time.
                match reader
                    .by_ref()
                    .take(READ_MAX)
                    .read_until(b'\n', &mut buffer)
                {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buffer);
                        let line = line.trim_end_matches(['\r', '\n']);
                        lock(&log).push(line);
                    }
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Bot Manager couldn't read a bot's output");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, command: &str) -> Spec {
        Spec {
            name: name.to_owned(),
            command: command.to_owned(),
            ..Spec::default()
        }
    }

    /// Polls until the bot is no longer running, or 10 s pass.
    fn settle(manager: &mut Manager, name: &str) -> Vec<Notice> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut notices = Vec::new();
        while Instant::now() < deadline {
            notices.extend(manager.poll(Instant::now()));
            if !manager.running(name) {
                return notices;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{name} didn't end");
    }

    /// Waits until the bot's output has `count` lines, or 5 s pass.
    fn lines(manager: &Manager, name: &str, count: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let lines = manager.lines(name, 100);
            if lines.len() >= count || Instant::now() > deadline {
                return lines;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_environment_reads_pairs_and_names_a_bad_entry_by_its_place_only() {
        assert_eq!(
            env_pairs("TOKEN=abc; PREFIX = ! \n# a comment\nQUOTED=\"a b\"\n\n").expect("pairs"),
            vec![
                ("TOKEN".to_owned(), "abc".to_owned()),
                ("PREFIX".to_owned(), "!".to_owned()),
                ("QUOTED".to_owned(), "a b".to_owned()),
            ]
        );
        assert_eq!(env_pairs("").expect("none"), vec![]);
        let error = env_pairs("A=1;secret-without-equals").expect_err("bad");
        assert_eq!(error, "environment entry 2 isn't KEY=VALUE");
        assert!(!error.contains("secret"));
        assert!(env_pairs("BAD KEY=1").is_err());
        assert!(env_pairs("=1").is_err());
    }

    #[test]
    fn a_bot_needs_a_name_of_its_own_and_a_command() {
        let others = vec![spec("Alpha", "node a.js")];
        assert!(check(&spec("Beta", "node b.js"), &others).is_ok());
        assert!(check(&spec("alpha ", "node b.js"), &others).is_err());
        assert!(check(&spec(" ", "node b.js"), &others).is_err());
        assert!(check(&spec("Beta", "  "), &others).is_err());
        let mut bad = spec("Beta", "x");
        bad.env = "nope".to_owned();
        assert!(check(&bad, &others).is_err());
    }

    #[test]
    fn the_bots_are_kept_as_a_list_and_read_back() {
        let mut bot = spec("Alpha", "node index.js");
        bot.folder = "C:\\bots\\alpha".to_owned();
        bot.env = "TOKEN=x".to_owned();
        bot.autostart = true;
        bot.restart = true;
        let bots = vec![bot, spec("Beta", "python bot.py")];
        assert_eq!(specs(&kept(&bots)), bots);
        assert_eq!(specs(""), vec![]);
        assert_eq!(specs("not json"), vec![]);
    }

    #[test]
    fn output_loses_its_colours_and_a_name_makes_a_safe_file_name() {
        assert_eq!(plain("\u{1b}[32mready\u{1b}[0m\tok\u{7}"), "ready    ok");
        assert_eq!(log_name("My Bot/../x"), "bot-my_bot____x.log");
        assert_eq!(backoff(1), Duration::from_secs(1));
        assert_eq!(backoff(3), Duration::from_secs(4));
        assert_eq!(backoff(50), Duration::from_secs(30));
    }

    #[test]
    fn the_log_keeps_its_last_lines_and_cuts_long_ones() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut long = Log::open(Some(folder.path()), "x");
        let line = "a".repeat(LINE_MAX);
        for _ in 0..=LOG_FILE_MAX / LINE_MAX as u64 {
            long.push(&line);
        }
        assert!(
            folder.path().join("bot-x.old.log").exists(),
            "set aside while it runs"
        );
        assert!(long.size < LOG_FILE_MAX);
        let mut log = Log::open(None, "x");
        for index in 0..KEPT_LINES + 5 {
            log.push(&format!("line {index}"));
        }
        assert_eq!(log.lines.len(), KEPT_LINES);
        assert_eq!(log.lines.front().map(String::as_str), Some("line 5"));
        log.push(&"é".repeat(LINE_MAX));
        assert!(
            log.lines
                .back()
                .is_some_and(|line| line.len() <= LINE_MAX + 3)
        );
    }

    /// The window is woken for a bot only as it ends and as it's to start
    /// again.
    #[test]
    fn a_bot_needs_a_poll_only_as_it_ends_or_starts_again() {
        let mut manager = Manager::new(None);
        assert!(!manager.needs_poll(Instant::now()));
        let mut bot = spec("Crasher", "exit 3");
        bot.restart = true;
        manager.start(&bot).expect("it starts");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !manager.needs_poll(Instant::now()) {
            assert!(Instant::now() < deadline, "its end is noticed");
            std::thread::sleep(Duration::from_millis(20));
        }
        let ended = Instant::now();
        assert_eq!(manager.poll(ended).len(), 1, "it crashed");
        assert!(manager.busy() && !manager.needs_poll(ended), "it waits");
        assert!(manager.needs_poll(ended + BACKOFF_MAX), "its wait is over");
    }

    #[cfg(unix)]
    #[test]
    fn a_bot_runs_in_its_folder_with_its_environment_and_its_output_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let logs = folder.path().join("logs");
        let mut manager = Manager::new(Some(logs.clone()));
        let mut bot = spec("Echo", "echo \"$GREETING from $(pwd)\"; echo oops >&2");
        bot.env = "GREETING=hello".to_owned();
        bot.folder = folder.path().display().to_string();
        let pid = manager.start(&bot).expect("it starts");
        assert!(pid > 0);
        let notices = settle(&mut manager, "Echo");
        assert_eq!(notices, vec![]);
        assert_eq!(manager.view("Echo", Instant::now()).status, Status::Exited);
        let lines = lines(&manager, "Echo", 4);
        let shown = lines.join("\n");
        assert!(
            shown.contains(&format!("hello from {}", folder.path().display())),
            "{shown}"
        );
        assert!(shown.contains("oops"), "{shown}");
        let file = std::fs::read_to_string(logs.join("bot-echo.log")).expect("the log file");
        assert!(file.contains("hello from"), "{file}");
        manager.clear_lines("Echo");
        assert!(manager.lines("Echo", 10).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_bot_asked_to_stop_stops_with_what_it_started() {
        let mut manager = Manager::new(None);
        let bot = spec("Sleeper", "sleep 30 & sleep 30");
        manager.start(&bot).expect("it starts");
        assert!(manager.start(&bot).is_err(), "not twice");
        assert!(manager.busy());
        manager.stop("Sleeper");
        assert!(matches!(
            manager.view("Sleeper", Instant::now()).status,
            Status::Stopping { .. }
        ));
        let notices = settle(&mut manager, "Sleeper");
        assert_eq!(notices, vec![], "a stop asked isn't a crash");
        assert_eq!(
            manager.view("Sleeper", Instant::now()).status,
            Status::Stopped
        );
        assert!(!manager.busy());
    }

    #[cfg(unix)]
    #[test]
    fn a_crashed_bot_starts_again_later_and_gives_up_after_too_many_crashes() {
        let mut manager = Manager::new(None);
        let mut bot = spec("Crasher", "exit 3");
        bot.restart = true;
        manager.start(&bot).expect("it starts");
        let notices = settle(&mut manager, "Crasher");
        assert!(
            matches!(
                notices.as_slice(),
                [Notice::Crashed { code: Some(3), again_in: Some(wait), .. }]
                    if *wait == Duration::from_secs(1)
            ),
            "{notices:?}"
        );
        let view = manager.view("Crasher", Instant::now());
        assert_eq!(view.status, Status::Crashed { code: Some(3) });
        assert!(view.again_in.is_some());
        assert!(manager.busy(), "waiting to start again");
        let mut gave_up = false;
        for _ in 0..CRASHES_MAX + 1 {
            // Past the wait: it starts again, and crashes again.
            let _ = manager.poll(Instant::now() + BACKOFF_MAX);
            let notices = settle(&mut manager, "Crasher");
            if notices.contains(&Notice::GaveUp {
                name: "Crasher".to_owned(),
            }) {
                gave_up = true;
                break;
            }
        }
        assert!(gave_up);
        let view = manager.view("Crasher", Instant::now());
        assert_eq!(view.status, Status::GaveUp { code: Some(3) });
        assert_eq!(view.restarts, u32::try_from(CRASHES_MAX).expect("small"));
        assert!(!manager.busy());
        // Started by hand, it counts afresh.
        manager.start(&bot).expect("it starts again");
        assert_eq!(manager.view("Crasher", Instant::now()).restarts, 0);
        manager.stop_all();
    }

    #[cfg(unix)]
    #[test]
    fn a_crash_without_restart_waits_for_a_start_by_hand() {
        let mut manager = Manager::new(None);
        manager.start(&spec("Once", "exit 1")).expect("it starts");
        let notices = settle(&mut manager, "Once");
        assert!(matches!(
            notices.as_slice(),
            [Notice::Crashed { again_in: None, .. }]
        ));
        assert!(!manager.busy());
        let _ = manager.poll(Instant::now() + Duration::from_secs(600));
        assert!(!manager.running("Once"));
    }

    #[test]
    fn a_bot_in_a_missing_folder_fails_to_start_and_says_so() {
        let mut manager = Manager::new(None);
        let mut bot = spec("Lost", "echo hi");
        bot.folder = "/no/such/folder/anywhere".to_owned();
        let error = manager.start(&bot).expect_err("no folder");
        assert!(error.contains("folder"));
        assert_eq!(
            manager.view("Lost", Instant::now()).status,
            Status::Failed(error)
        );
        manager.forget("Lost");
        assert_eq!(manager.view("Lost", Instant::now()).status, Status::Stopped);
    }
}
