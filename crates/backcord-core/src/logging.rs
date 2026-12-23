use std::{fs::File, path::Path, process::Stdio, sync::OnceLock};

use std::sync::atomic::{AtomicBool, Ordering};

use tracing_subscriber::{filter::LevelFilter, prelude::*};

/// Advanced's Detailed Logs: BACKCORD's own debug lines too.
static DETAILED: AtomicBool = AtomicBool::new(false);

/// Detailed Logs turned on or off, from now on.
pub fn set_detailed(on: bool) {
    DETAILED.store(on, Ordering::Relaxed);
    tracing::callsite::rebuild_interest_cache();
}

pub fn init() {
    start(
        tracing_subscriber::registry().with(tracing_subscriber::fmt::layer().with_filter(filter())),
    );
}

/// Takes BACKCORD's lines from now on. Not with `try_init`, which also takes
/// every line dependencies write through the `log` crate, only for
/// [`filter`] to drop each: the renderer writes some for each
/// thing it draws, which cost nothing with no logger there.
fn start(subscriber: impl tracing::Subscriber + Send + Sync) {
    // Several tests in one process may call this; the first subscriber stays.
    tracing::subscriber::set_global_default(subscriber).ok();
}

/// Logs to standard error, for a worker whose standard output is for BACKCORD.
/// Colours only on a console: a worker's standard error is often BACKCORD's
/// log file (`for_worker`), where they came out as escape codes.
pub fn init_to_stderr() {
    use std::io::IsTerminal as _;
    start(
        tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_ansi(std::io::stderr().is_terminal())
                .with_writer(std::io::stderr)
                .with_filter(filter()),
        ),
    );
}

/// Logs to `path`, for a BACKCORD started without a console, as from Windows'
/// Explorer. Each start adds to it; one past [`LOG_FILE_SIZE`] starts over.
/// Falls back to standard output when the file won't open.
pub fn init_to_file(path: &Path) {
    if let Some(directory) = path.parent() {
        let _ = std::fs::create_dir_all(directory);
    }
    let Ok(file) = open_log(path) else {
        return init();
    };
    let writer = file.try_clone().map(|file| {
        std::sync::Mutex::new(Capped {
            file,
            path: path.to_owned(),
        })
    });
    let _ = LOG_FILE.set(file);
    let Ok(writer) = writer else {
        return init();
    };
    start(
        tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter()),
        ),
    );
}

/// The log file, started over whenever it's past [`LOG_FILE_SIZE`], the
/// workers' lines counted too. It's emptied through a handle of its own, as
/// one opened to append can't be cut on Windows; those go on at its new end.
struct Capped {
    file: File,
    path: std::path::PathBuf,
}

impl std::io::Write for Capped {
    fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
        if self
            .file
            .metadata()
            .is_ok_and(|known| known.len() > LOG_FILE_SIZE)
        {
            let _ = File::create(&self.path);
        }
        self.file.write(line)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// The log file to add to, emptied first when it's past [`LOG_FILE_SIZE`].
/// A file opened to append can't be cut on Windows (`set_len` is refused
/// there), which left a full log never written again, so a full one is
/// made anew before it's opened.
fn open_log(path: &Path) -> std::io::Result<File> {
    if std::fs::metadata(path).is_ok_and(|known| known.len() > LOG_FILE_SIZE) {
        File::create(path)?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// Where a worker BACKCORD starts writes its logs: BACKCORD's log file, or BACKCORD's
/// own standard error.
pub fn for_worker() -> Stdio {
    LOG_FILE
        .get()
        .and_then(|file| file.try_clone().ok())
        .map_or_else(Stdio::inherit, Stdio::from)
}

static LOG_FILE: OnceLock<File> = OnceLock::new();

const LOG_FILE_SIZE: u64 = 4 << 20;

// Dependency debug logs can contain tokens or message content. Keep them off.
// `BACKCORD_LOG=debug` shows BACKCORD's own, such as what Go Live's servers say.
// Detailed Logs does the same from Settings, without a restart.
fn filter() -> tracing_subscriber::filter::FilterFn<impl Fn(&tracing::Metadata<'_>) -> bool> {
    let asked = std::env::var("BACKCORD_LOG").is_ok_and(|level| level == "debug");
    tracing_subscriber::filter::filter_fn(move |meta| {
        let level = if asked || DETAILED.load(Ordering::Relaxed) {
            LevelFilter::DEBUG
        } else {
            LevelFilter::INFO
        };
        ours(meta.target()) && *meta.level() <= level
    })
    // Never below debug, so what's finer is passed over without asking.
    .with_max_level_hint(LevelFilter::DEBUG)
}

/// Whether `target` is BACKCORD's own: `backcord`, `backcord_core`,
/// `backcord_discord`, the window's `backcord_iced` and
/// `backcord_iced_kit`, and their modules, as `Targets` matched them.
fn ours(target: &str) -> bool {
    [
        "backcord",
        "backcord_core",
        "backcord_discord",
        "backcord_iced",
        "backcord_iced_kit",
    ]
    .iter()
    .any(|crate_name| {
        target
            .strip_prefix(crate_name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    #[test]
    fn only_backcords_own_lines_are_logged() {
        assert!(super::ours("backcord"));
        assert!(super::ours("backcord_core::voice"));
        assert!(super::ours("backcord_discord::api"));
        assert!(
            super::ours("backcord_iced::smooth"),
            "the window's own: Upscale's and AI Smoothness's lines"
        );
        assert!(!super::ours("backcord_discordx"));
        assert!(!super::ours("reqwest::connect"));
    }

    #[test]
    fn a_log_that_fills_while_it_runs_starts_over() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("backcord.log");
        let file = super::open_log(&path).unwrap();
        let mut worker = file.try_clone().unwrap();
        let mut log = super::Capped {
            file,
            path: path.clone(),
        };
        worker
            .write_all(&vec![b'x'; super::LOG_FILE_SIZE as usize + 1])
            .unwrap();
        writeln!(log, "fresh").unwrap();
        writeln!(worker, "worker").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh\nworker\n");
    }

    #[test]
    fn a_full_log_starts_over_and_takes_what_comes_after() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("backcord.log");
        std::fs::write(&path, vec![b'x'; super::LOG_FILE_SIZE as usize + 1]).unwrap();
        let mut file = super::open_log(&path).unwrap();
        writeln!(file, "fresh").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh\n");
        // One under the size keeps what it had.
        let mut file = super::open_log(&path).unwrap();
        writeln!(file, "more").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh\nmore\n");
    }
}
