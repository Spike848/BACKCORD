//! What's left behind when BACKCORD closes unexpectedly: a panic on the
//! window's thread ends the program, and the release, a Windows program
//! without a console, would end without a word. The hook installed first
//! thing writes the panic, where it happened, its thread, a backtrace and
//! the build to `backcord.log`, and, for the window's thread, to a report
//! of its own in the data folder (`crash-YYYYMMDD-HHMMSS.txt`, the last
//! [`KEPT`] kept). The next start tells of a report it hasn't yet
//! ([`unseen`]), so it can be sent by whoever had it; nothing is sent
//! anywhere. Anything shaped like a token or a password is taken out
//! first ([`scrub`]). See docs/client/window.md.

use std::{
    backtrace::Backtrace,
    fs,
    io::Write,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
};

/// How many reports the data folder keeps, the newest.
pub const KEPT: usize = 5;
/// The start of a report's name; the rest is when, and `.txt`.
const PREFIX: &str = "crash-";
/// Names the newest report a start has told of already.
const TOLD: &str = "crash-told";
/// What stands in for a secret taken out of a report.
const HIDDEN: &str = "[hidden]";

/// Writes every panic to the log, and a panic on the window's thread, which
/// ends BACKCORD, to a report in `folder` too; then does what Rust does
/// anyway (prints it, for a console started from). wgpu's panics as a frame
/// finds the GPU lost end nothing, so they leave no report.
pub fn install(folder: &Path, build: String) {
    let folder = folder.to_owned();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        let backtrace = Backtrace::force_capture();
        let report = report(info, thread, &build, &backtrace.to_string());
        tracing::error!("BACKCORD panicked\n{report}");
        if thread == "main" && !backcord_iced::gpu_panic() {
            match write(&folder, &report) {
                Ok(path) => tracing::error!(path = %path.display(), "crash report written"),
                Err(error) => tracing::error!(%error, "could not write the crash report"),
            }
        }
        usual(info);
    }));
}

/// A panic's report, secrets taken out.
fn report(info: &PanicHookInfo<'_>, thread: &str, build: &str, backtrace: &str) -> String {
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .map_or_else(
            || "(no message)".to_owned(),
            |message| without_sliced(&message),
        );
    let place = info.location().map_or_else(
        || "unknown".to_owned(),
        |at| format!("{}:{}:{}", at.file(), at.line(), at.column()),
    );
    scrub(&format!(
        "BACKCORD closed unexpectedly.\n\n\
         Build: {build}\n\
         When: {}\n\
         System: {} {}\n\
         Thread: {thread}\n\
         Panic: {message}\n\
         At: {place}\n\n\
         Backtrace:\n{backtrace}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    ))
}

/// Writes `report` as a new report in `folder`, then lets the oldest go
/// past [`KEPT`].
fn write(folder: &Path, report: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    // Two in one second (a panic while the first is written) get a number.
    let mut file = None;
    for count in 1..10 {
        let name = if count == 1 {
            format!("{PREFIX}{stamp}.txt")
        } else {
            format!("{PREFIX}{stamp}-{count}.txt")
        };
        let path = folder.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(opened) => {
                file = Some((path, opened));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let (path, mut opened) =
        file.ok_or_else(|| std::io::Error::other("too many reports in one second"))?;
    opened.write_all(report.as_bytes())?;
    opened.sync_all()?;
    keep_newest(folder, KEPT);
    Ok(path)
}

/// The reports in `folder`, oldest first, as their names sort.
fn reports(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(".txt"))
        })
        .collect();
    found.sort();
    found
}

/// Removes all but the newest `kept` reports.
fn keep_newest(folder: &Path, kept: usize) {
    let found = reports(folder);
    let over = found.len().saturating_sub(kept);
    for old in &found[..over] {
        let _ = fs::remove_file(old);
    }
}

/// The newest report in `folder` a start hasn't told of yet, which is
/// told of from now on: the window says BACKCORD closed unexpectedly once
/// for each.
pub fn unseen(folder: &Path) -> Option<PathBuf> {
    let newest = reports(folder).pop()?;
    let name = newest.file_name()?.to_str()?.to_owned();
    let told = folder.join(TOLD);
    if fs::read_to_string(&told).is_ok_and(|was| was.trim() == name) {
        return None;
    }
    if let Err(error) = fs::write(&told, &name) {
        tracing::warn!(%error, "could not note the crash report as told of");
    }
    Some(newest)
}

/// A panic's `message` without the text that was being cut, which Rust puts
/// in it ("byte index 4 is not a char boundary; it is inside 'é' (bytes 3..5)
/// of `…`") and which can be somebody's message or name: its size stands in
/// for it. Where it was cut, and inside which character, stay.
fn without_sliced(message: &str) -> String {
    let cut = message.contains("byte index") || message.contains("when slicing");
    // To the last mark: the text can have some of its own.
    match (message.find('`'), message.rfind('`')) {
        (Some(first), Some(last)) if cut && first < last => {
            let text = &message[first + 1..last];
            format!(
                "{}`{HIDDEN}` ({} characters, {} bytes){}",
                &message[..first],
                text.chars().count(),
                text.len(),
                &message[last + 1..]
            )
        }
        _ => message.to_owned(),
    }
}

/// `text` with the name and password of each address in it, as a proxy's
/// `socks5://name:password@host`, as `[hidden]`.
fn without_logins(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let ends = |c: char| c.is_whitespace() || "/?#\"'`<>".contains(c);
        let end = after.find(ends).unwrap_or(after.len());
        rest = match after[..end].rfind('@') {
            Some(login) => {
                out.push_str(HIDDEN);
                &after[login..]
            }
            None => after,
        };
    }
    out.push_str(rest);
    out
}

/// `text` without anything shaped like a secret: an address's login, a
/// Discord token, a long mixed-case run of letters and digits (a key, a
/// cookie), a key in hex, and whatever follows a word naming one (`token`, `password`, `secret`,
/// `authorization`, `cookie`, `ticket`), each as `[hidden]`.
pub fn scrub(text: &str) -> String {
    let text = &without_logins(text);
    let mut out = String::with_capacity(text.len());
    // The word after a word naming a secret goes, if it follows closely
    // (`token: "…"`, `password=…`, `Authorization: Bearer …`).
    let mut hiding = false;
    let mut gap = 0;
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String, hiding: &mut bool, gap: &mut usize| {
        if run.is_empty() {
            return;
        }
        let lower = run.to_ascii_lowercase();
        if *hiding && *gap <= 4 {
            out.push_str(HIDDEN);
            // A scheme's name goes on to its value.
            *hiding = matches!(lower.as_str(), "bearer" | "bot" | "basic");
        } else if secret_shaped(run) {
            out.push_str(HIDDEN);
            *hiding = false;
        } else {
            let named = [
                "token",
                "password",
                "secret",
                "authorization",
                "cookie",
                "ticket",
            ]
            .iter()
            .filter_map(|word| lower.find(word).map(|at| at + word.len()))
            .min();
            match named.and_then(|end| run[end..].find('=').map(|at| end + at + 1)) {
                // `cookie=…` in one run: what's after its `=` goes.
                Some(value) => {
                    out.push_str(&run[..value]);
                    out.push_str(HIDDEN);
                    *hiding = false;
                }
                None => {
                    out.push_str(run);
                    *hiding = named.is_some();
                }
            }
        }
        *gap = 0;
        run.clear();
    };
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || "_-.+/=".contains(character) {
            run.push(character);
        } else {
            flush(&mut run, &mut out, &mut hiding, &mut gap);
            if character == '\n' {
                hiding = false;
            }
            gap += 1;
            out.push(character);
        }
    }
    flush(&mut run, &mut out, &mut hiding, &mut gap);
    out
}

/// Whether a run of word characters looks like a secret: a Discord token
/// (three parts of base64 between dots, or `mfa.` and one), or a long
/// run with capitals, small letters and digits all in it, or a key in hex
/// (the headless panel's, the MCP server's). A commit's hash, 8 or 40 digits
/// of hex, stays.
fn secret_shaped(run: &str) -> bool {
    let hex_key = |part: &str| {
        part.len() >= 32 && part.len() != 40 && part.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    if run.split(['.', '/', '=']).any(hex_key) {
        return true;
    }
    let parts: Vec<&str> = run.split('.').collect();
    if let [first, second, third] = parts.as_slice()
        && first.len() >= 18
        && second.len() >= 5
        && third.len() >= 20
    {
        return true;
    }
    if run.starts_with("mfa.") && run.len() >= 40 {
        return true;
    }
    run.len() >= 32
        && run.chars().any(|c| c.is_ascii_uppercase())
        && run.chars().any(|c| c.is_ascii_lowercase())
        && run.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_keeps_no_token_or_password() {
        let token = "MTIzNDU2Nzg5MDEyMzQ1Njc4.GaBcDe.abcdefghijklmnopqrstuvwxyz0123";
        let text = format!(
            "called `Result::unwrap()` on {{ token: \"{token}\", password: \"hunter2\", \
             headers: Authorization: Bearer abc.def, cookie=__dcfduid=1a2b; raw {token} \
             mfa.AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdefgh }}"
        );
        let scrubbed = scrub(&text);
        for secret in [token, "hunter2", "abc.def", "__dcfduid", "mfa.AbCd"] {
            assert!(!scrubbed.contains(secret), "{secret} in {scrubbed}");
        }
        assert!(scrubbed.contains("Result::unwrap()"), "{scrubbed}");
        assert!(scrubbed.contains("token: \"[hidden]\""), "{scrubbed}");
    }

    #[test]
    fn a_report_keeps_what_finds_the_fault() {
        let text = "Build: BACKCORD v1.7.7 · Stable · 59391f96 · 2026-12-04\n\
                    Panic: byte index 4 is not a char boundary; it is inside '恩' (bytes 3..6) of `肖恩６２シ`\n\
                    At: crates/backcord-iced/src/looks.rs:536:16\n\
                    59391f96a1b2c3d4e5f60718293a4b5c6d7e8f90";
        assert_eq!(scrub(text), text);
    }

    #[test]
    fn a_report_keeps_no_key_or_proxys_login() {
        let panel = "0123456789abcdef0123456789abcdef0123456789abcdef";
        let agent = "00112233445566778899aabbccddeeff";
        let text = format!(
            "http://127.0.0.1:8080/?key={panel} said {agent}; socks5://anna:pa55@10.0.0.1:1080 \
             and https://example.com/a@b"
        );
        let scrubbed = scrub(&text);
        for secret in [panel, agent, "anna", "pa55"] {
            assert!(!scrubbed.contains(secret), "{secret} in {scrubbed}");
        }
        assert!(scrubbed.contains("socks5://[hidden]@10.0.0.1:1080"));
        assert!(scrubbed.contains("https://example.com/a@b"), "{scrubbed}");
    }

    /// Rust names the whole text a cut failed in, a message's too.
    #[test]
    fn a_report_keeps_no_text_that_was_being_cut() {
        let private = "caf\u{e9}, see `you` at nine";
        let caught = std::panic::catch_unwind(|| private[..std::hint::black_box(4)].len());
        let payload = caught.expect_err("cut inside a character");
        let message = payload.downcast_ref::<String>().expect("words");
        let kept = without_sliced(message);
        assert!(!kept.contains("nine") && !kept.contains("you"), "{kept}");
        assert!(kept.contains("byte index 4"), "{kept}");
        assert_eq!(
            without_sliced("begin <= end (4 <= 1) when slicing `a `b` c`[...]"),
            "begin <= end (4 <= 1) when slicing `[hidden]` (7 characters, 7 bytes)[...]"
        );
        // Other panics' words stay whole.
        let other = "called `Option::unwrap()` on a `None` value";
        assert_eq!(without_sliced(other), other);
    }

    #[test]
    fn the_last_five_reports_are_kept_and_each_told_of_once() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(unseen(folder.path()), None);
        for second in 0..7 {
            let name = format!("{PREFIX}20261204-1200{second:02}.txt");
            fs::write(folder.path().join(name), "report").expect("a report");
        }
        fs::write(folder.path().join("backcord.log"), "log").expect("the log");
        keep_newest(folder.path(), KEPT);
        let left = reports(folder.path());
        assert_eq!(left.len(), KEPT);
        assert!(left[0].ends_with("crash-20261204-120002.txt"));
        assert!(folder.path().join("backcord.log").exists());
        let newest = unseen(folder.path()).expect("one not told of");
        assert!(newest.ends_with("crash-20261204-120006.txt"));
        assert_eq!(unseen(folder.path()), None, "told of once");
        let path = write(folder.path(), "another").expect("written");
        assert_eq!(unseen(folder.path()), Some(path));
        assert_eq!(reports(folder.path()).len(), KEPT);
    }
}
