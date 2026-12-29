//! The report a person copies to say what went wrong: this BACKCORD, the
//! system, the graphics card, the settings that matter, the times the window
//! stopped answering (`hang_watch.rs`), the week's slow frames while they're
//! noted (`slow_frames.rs`) and the log's last warnings and errors. It's made
//! when asked, shown before it's copied, and sent nowhere.
//!
//! What the log says is cleaned by what may stay, not by what must go: a word
//! stays only if it's among those BACKCORD's own errors and the system's are
//! written with (`problem_report/words.txt`), and a number only if it's short
//! and alone. Names, messages, addresses, paths, ids and passwords aren't
//! among them, however they're written.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    io::{Read as _, Seek as _, SeekFrom},
    path::Path,
    sync::LazyLock,
};

/// How much of the log's end is read, and the lines of it reported.
const TAIL: u64 = 256 << 10;
const LINES: usize = 20;
/// The most characters of a line.
const LINE: usize = 300;
/// What stands for words taken out.
const REMOVED: &str = "[removed]";

static WORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    include_str!("problem_report/words.txt")
        .split_whitespace()
        .collect()
});

/// What's said in a log line's `key=` that may stay, cleaned; any other key's
/// value goes whole.
const KEYS: [&str; 9] = [
    "error", "why", "reason", "status", "code", "kind", "step", "failed", "tries",
];
/// After one of these with `:` or `=` nothing more of the line stays.
const SECRETS: [&str; 16] = [
    "token",
    "password",
    "passwords",
    "passphrase",
    "secret",
    "secrets",
    "authorization",
    "cookie",
    "cookies",
    "ticket",
    "key",
    "session",
    "fingerprint",
    "nonce",
    "credential",
    "credentials",
];
const PUNCTUATION: [char; 12] = ['(', ')', '[', ']', '{', '}', ',', '.', ';', ':', '!', '?'];

/// What the window knows for the report.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// This BACKCORD's version and channel.
    pub version: String,
    /// The settings that matter and how each is: words of BACKCORD's own
    /// alone, so nothing the person wrote can be among them.
    pub settings: Vec<(&'static str, &'static str)>,
    /// The names it knows, of accounts, people, servers and channels, taken
    /// out even where they're common words.
    pub names: Vec<String>,
}

/// The report, in English, for whoever reads it. It reads the log in the data
/// folder `root`: off the window's thread.
pub fn make(root: &Path, facts: &Facts) -> String {
    let mut names = facts.names.clone();
    names.extend(own_names());
    let names = Names::new(&names);
    let mut report = format!(
        "BACKCORD report\nVersion: {}\nSystem: {}\n",
        printable(&facts.version),
        printable(&machine::system())
    );
    let cards = machine::cards();
    if cards.is_empty() {
        report.push_str("Graphics card: unknown\n");
    }
    for card in cards {
        let _ = writeln!(report, "Graphics card: {}", printable(&card));
    }
    report.push_str("\nSettings\n");
    for (name, value) in &facts.settings {
        let _ = writeln!(report, "{name}: {value}");
    }
    report.push_str("\nTimes the window stopped answering\n");
    let hangs = crate::hang_watch::kept(root);
    if hangs.is_empty() {
        report.push_str("none kept\n");
    }
    for hang in hangs {
        let _ = writeln!(report, "{}", hang.line());
    }
    if crate::slow_frames::on() {
        report.push_str("\nSlow frames of the last seven days\n");
        for line in crate::slow_frames::summary(&crate::slow_frames::kept(root)) {
            let _ = writeln!(report, "{line}");
        }
    }
    report.push_str("\nLast warnings and errors\n");
    let errors = last_errors(&log_tail(&root.join("backcord.log")), &names);
    if errors.is_empty() {
        report.push_str("none in the log\n");
    }
    for line in errors {
        report.push_str(&line);
        report.push('\n');
    }
    report
}

/// The person's name and the computer's, as the system has them.
fn own_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "USERNAME",
        "USER",
        "LOGNAME",
        "USERDOMAIN",
        "COMPUTERNAME",
        "HOSTNAME",
    ]
    .iter()
    .filter_map(|name| std::env::var(name).ok())
    .collect();
    for home in ["USERPROFILE", "HOME"] {
        if let Some(home) = std::env::var_os(home)
            && let Some(name) = Path::new(&home).file_name()
        {
            names.push(name.to_string_lossy().into_owned());
        }
    }
    names
}

/// The start of what the system or a driver says of itself, in plain letters.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_ascii_graphic() || *letter == ' ')
        .take(80)
        .collect()
}

/// The end of the log, from the start of a line.
fn log_tail(path: &Path) -> String {
    let read = || -> std::io::Result<String> {
        let mut file = std::fs::File::open(path)?;
        let from = file.metadata()?.len().saturating_sub(TAIL);
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(TAIL).read_to_end(&mut bytes)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Ok(match text.split_once('\n') {
            Some((_, whole)) if from > 0 => whole.to_owned(),
            _ => text,
        })
    };
    read().unwrap_or_default()
}

/// The last warnings and errors in `log`, oldest first, cleaned; one said
/// again and again shows once, as it was last, with how many times.
fn last_errors(log: &str, names: &Names) -> Vec<String> {
    let mut found: Vec<(&str, String, usize)> = Vec::new();
    for line in log.lines().rev() {
        let Some((stamp, said)) = clean_line(line, names) else {
            continue;
        };
        if let Some((_, _, times)) = found.iter_mut().find(|(_, one, _)| *one == said) {
            *times += 1;
        } else if found.len() < LINES {
            found.push((stamp, said, 1));
        }
    }
    found.reverse();
    found
        .into_iter()
        .map(|(stamp, said, times)| match times {
            1 => format!("{stamp} {said}"),
            _ => format!("{stamp} {said} ({times} times)"),
        })
        .collect()
}

/// A log line's time, and its level, module and words cleaned; none for one
/// that isn't a warning or an error, or is the rest of the one above.
fn clean_line<'a>(line: &'a str, names: &Names) -> Option<(&'a str, String)> {
    let (stamp, rest) = line.split_once(char::is_whitespace)?;
    let timed = (19..=35).contains(&stamp.len())
        && stamp.starts_with("20")
        && stamp
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"-+:.TZ".contains(&byte));
    let (level, rest) = rest.trim_start().split_once(char::is_whitespace)?;
    if !timed || !matches!(level, "WARN" | "ERROR") {
        return None;
    }
    let rest = rest.trim_start();
    let (module, words) = match rest.split_once(": ") {
        Some((module, words)) if own_module(module) => (module, words),
        _ => (REMOVED, rest),
    };
    let said = format!("{level} {module}: {}", clean(words, names));
    Some((stamp, said.chars().take(LINE).collect()))
}

/// Whether it's where in BACKCORD a line was written.
fn own_module(module: &str) -> bool {
    module.starts_with("backcord")
        && module.len() <= 80
        && module
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_:".contains(&byte))
}

/// Names as the words they're made of, by the first one.
struct Names(HashMap<String, Vec<Vec<String>>>);

impl Names {
    fn new(names: &[String]) -> Self {
        let mut by_first: HashMap<String, Vec<Vec<String>>> = HashMap::new();
        for name in names {
            let words: Vec<String> = name.split_whitespace().map(core).collect();
            if let Some(first) = words.first()
                && !(words.len() == 1 && first.chars().count() < 2)
            {
                by_first.entry(first.clone()).or_default().push(words);
            }
        }
        Self(by_first)
    }

    /// How many of the first of `words` are a name; the longest one.
    fn at(&self, words: &[String]) -> usize {
        words
            .first()
            .and_then(|first| self.0.get(first))
            .into_iter()
            .flatten()
            .filter(|name| words.starts_with(name))
            .map(Vec::len)
            .max()
            .unwrap_or(0)
    }
}

/// A word without the punctuation around it, in small letters.
fn core(word: &str) -> String {
    word.trim_matches(PUNCTUATION).to_lowercase()
}

/// Whether what this names stays unsaid: `token`, and `access_token` too.
fn secret(word: &str) -> bool {
    SECRETS.iter().any(|secret| word.ends_with(secret))
}

/// What became of a word.
enum Piece {
    Stays(String),
    Number(String),
    /// Taken out, and it had digits: a number beside it goes too.
    Digits,
    Gone,
}

/// `text` with only what may stay; see the top of the file.
fn clean(text: &str, names: &Names) -> String {
    let text = unquoted(text);
    // Each `key=value` as `key=` and `value`, so a value is met as a word.
    let mut items: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        match keyed(word) {
            Some(at) => {
                items.push(&word[..at]);
                if at < word.len() {
                    items.push(&word[at..]);
                }
            }
            None => items.push(word),
        }
    }
    let cores: Vec<String> = items.iter().map(|item| core(item)).collect();
    let mut pieces = Vec::new();
    let (mut at, mut in_path, mut in_value) = (0, false, false);
    while at < items.len() {
        let (item, word) = (items[at], &cores[at]);
        let named = names.at(&cores[at..]);
        at += 1;
        if keyed(item) == Some(item.len()) {
            let key = word.trim_end_matches('=');
            if secret(key) {
                pieces.push(Piece::Gone);
                break;
            }
            in_path = false;
            in_value = !KEYS.contains(&key);
            pieces.push(if in_value {
                Piece::Gone
            } else {
                Piece::Stays(format!("{key}="))
            });
            continue;
        }
        if in_path || in_value {
            // A path may have spaces: what follows it is after a colon.
            in_path &= !item.ends_with(':');
            pieces.push(Piece::Gone);
            continue;
        }
        if item.ends_with(':') && secret(word) {
            pieces.push(Piece::Gone);
            break;
        }
        if matches!(word.as_str(), "bearer" | "basic") {
            pieces.push(Piece::Gone);
            at += 1;
            continue;
        }
        if named > 0 {
            pieces.push(Piece::Gone);
            at += named - 1;
            continue;
        }
        if item.contains(['/', '\\']) {
            in_path = !item.contains("://") && !item.ends_with(':');
            pieces.push(Piece::Digits);
            continue;
        }
        let plain = item.trim_matches(PUNCTUATION);
        pieces.push(if number(plain) {
            Piece::Number(item.to_owned())
        } else if WORDS.contains(plain) {
            Piece::Stays(item.to_owned())
        } else if plain.contains(|letter: char| letter.is_numeric()) {
            Piece::Digits
        } else {
            Piece::Gone
        });
    }
    joined(&pieces)
}

/// The pieces that stay, with one mark for each run of those that don't. A
/// number beside another, as in a phone number or a date, goes too.
fn joined(pieces: &[Piece]) -> String {
    let digits = |at: Option<usize>| {
        at.and_then(|at| pieces.get(at))
            .is_some_and(|piece| matches!(piece, Piece::Number(_) | Piece::Digits))
    };
    let mut said = String::new();
    let mut removed = false;
    for (at, piece) in pieces.iter().enumerate() {
        let stays = match piece {
            Piece::Stays(word) => Some(word),
            Piece::Number(word) if !digits(at.checked_sub(1)) && !digits(Some(at + 1)) => {
                Some(word)
            }
            _ => None,
        };
        let word = match stays {
            Some(word) => word.as_str(),
            None if removed => continue,
            None => REMOVED,
        };
        removed = stays.is_none();
        if !said.is_empty() && !said.ends_with('=') {
            said.push(' ');
        }
        said.push_str(word);
    }
    said
}

/// Where the value of a `key=value` starts.
fn keyed(word: &str) -> Option<usize> {
    let at = word.find('=')?;
    let key = word[..at].trim_start_matches(PUNCTUATION);
    let plain = !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte));
    plain.then_some(at + 1)
}

/// Whether it's a number too short to be an id, a phone or a code sent to
/// someone: an error's, a count, a time or a percentage; or one of Windows'
/// own errors, as `0x80070005`.
fn number(word: &str) -> bool {
    if let Some(hex) = word.strip_prefix("0x") {
        return hex.len() == 8
            && hex.starts_with(['8', 'c', 'C'])
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    let word = ["ms", "s", "%"]
        .iter()
        .find_map(|unit| word.strip_suffix(unit))
        .unwrap_or(word);
    let (whole, part) = word.split_once('.').unwrap_or((word, "0"));
    let digits = |text: &str, most: usize| {
        (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    digits(whole, 5) && digits(part, 3)
}

/// `text` without what's between quotation marks, marks included; to its end
/// when they don't close.
fn unquoted(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut before = ' ';
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let close = match letter {
            '"' | '`' => Some(letter),
            '“' | '„' => Some('”'),
            '«' => Some('»'),
            '‘' => Some('’'),
            // Not an apostrophe, as in `couldn't`.
            '\'' if !before.is_alphanumeric() => Some(letter),
            _ => None,
        };
        before = letter;
        let Some(close) = close else {
            plain.push(letter);
            continue;
        };
        while let Some(inside) = letters.next() {
            if inside == '\\' {
                letters.next();
            } else if inside == close
                && !(close == '\'' && letters.peek().is_some_and(|next| next.is_alphanumeric()))
            {
                break;
            }
        }
        // A word that's in no list, in its place.
        plain.push_str(" \u{fffc} ");
    }
    plain
}

#[cfg(windows)]
mod machine {
    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
            System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        },
        core::HSTRING,
    };

    /// Microsoft's own, which draws on the processor.
    const SOFTWARE: u32 = 0x1414;

    /// Which Windows this is.
    pub(super) fn system() -> String {
        let build = value("CurrentBuildNumber").unwrap_or_default();
        let name = match build.trim().parse::<u32>() {
            Ok(build) if build >= 22_000 => "Windows 11",
            Ok(_) => "Windows 10",
            Err(_) => return "Windows".to_owned(),
        };
        let release = value("DisplayVersion").unwrap_or_default();
        format!("{name} {release} (build {build})")
    }

    fn value(name: &str) -> Option<String> {
        let mut text = [0u16; 64];
        let mut size = u32::try_from(size_of_val(&text)).ok()?;
        // SAFETY: both names end with a zero and outlive the call; at most
        // `size` bytes are written to `text`, and a longer value is an error.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                &HSTRING::from(name),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        let end = text.iter().position(|letter| *letter == 0)?;
        (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
    }

    /// The graphics cards.
    pub(super) fn cards() -> Vec<String> {
        let mut cards = Vec::new();
        // SAFETY: calls on live objects.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return cards;
            };
            for at in 0..8 {
                let Ok(adapter) = factory.EnumAdapters(at) else {
                    break;
                };
                let Ok(card) = adapter.GetDesc() else {
                    continue;
                };
                let end = card
                    .Description
                    .iter()
                    .position(|letter| *letter == 0)
                    .unwrap_or(card.Description.len());
                let name = String::from_utf16_lossy(&card.Description[..end]);
                if card.VendorId != SOFTWARE && !cards.contains(&name) {
                    cards.push(name);
                }
            }
        }
        cards
    }
}

#[cfg(not(windows))]
mod machine {
    /// Which system this is.
    pub(super) fn system() -> String {
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = release
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
            .map_or(std::env::consts::OS, |name| name.trim_matches('"'));
        name.to_owned()
    }

    /// The graphics cards, as their maker's and model's numbers.
    pub(super) fn cards() -> Vec<String> {
        let mut cards = Vec::new();
        for at in 0..8 {
            let folder = format!("/sys/class/drm/card{at}/device");
            let read = |name: &str| std::fs::read_to_string(format!("{folder}/{name}"));
            if let (Ok(vendor), Ok(device)) = (read("vendor"), read("device")) {
                cards.push(format!("{} {}", vendor.trim(), device.trim()));
            }
        }
        cards
    }
}

#[cfg(test)]
mod tests;
