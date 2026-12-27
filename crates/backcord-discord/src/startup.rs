//! When each step of a start happens, for one line in the log once the
//! first snapshot from Discord is out, so starts can be compared:
//!
//! `startup: window 120 ms | cached snapshot shown 140 | gateway connect 300 |
//! hello 350 | READY 900 ms (40 KB wire, 300 KB json, 30 of 31 servers
//! partial) | first snapshot published 950`
//!
//! and one at the end of the start, once the window's first frame went to the
//! screen and the open chat shows messages:
//!
//! `startup: settings 60 ms | fonts 40 | graphics 110 | window 120 | first frame
//! 180 | presented 190 | session restored 150 | chat shown 240`
//!
//! `settings` is when the window had read its own and could be made, `fonts` and
//! `graphics` when their threads were done (`-` on the processor), `first frame`
//! when the window began to draw it, `presented` when it was handed to the
//! screen, and `session restored` when the account as last saved went to the
//! window (`-` when there was none before the chat).
//!
//! Times are from the process's start ([`begin`]). Each later IDENTIFY
//! logs a `reconnect:` line, its times from when it began connecting.

use std::{
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

static START: OnceLock<Instant> = OnceLock::new();
/// Unset until it happens.
static SETTINGS: AtomicU64 = AtomicU64::new(u64::MAX);
static WINDOW: AtomicU64 = AtomicU64::new(u64::MAX);
static CACHED: AtomicU64 = AtomicU64::new(u64::MAX);
static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
static PRESENTED: AtomicU64 = AtomicU64::new(u64::MAX);
static FONTS: AtomicU64 = AtomicU64::new(u64::MAX);
static GRAPHICS: AtomicU64 = AtomicU64::new(u64::MAX);
static CHAT: AtomicU64 = AtomicU64::new(u64::MAX);
/// Whether the line of what was seen went.
static SEEN: AtomicBool = AtomicBool::new(false);
/// Whether the `startup:` line went; later connections log `reconnect:`.
static LOGGED: AtomicBool = AtomicBool::new(false);
static CONNECTING: Mutex<Option<Connecting>> = Mutex::new(None);

/// One IDENTIFY's steps, in milliseconds from the process's start.
#[derive(Clone, Copy, Default)]
struct Connecting {
    began: u64,
    opened: Option<u64>,
    hello: Option<u64>,
    ready: Option<u64>,
    wire: u64,
    json: u64,
    partial: usize,
    servers: usize,
}

fn now() -> u64 {
    let start = START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn lock() -> std::sync::MutexGuard<'static, Option<Connecting>> {
    CONNECTING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The process started: first thing in `main`.
pub fn begin() {
    START.get_or_init(Instant::now);
}

/// The window read its settings and is about to be made.
pub fn settings_read() {
    let _ = SETTINGS.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// The window's fonts are ready.
pub fn fonts_ready() {
    let _ = FONTS.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// The graphics card's device and pipelines, made ahead of the window, are
/// ready.
pub fn graphics_ready() {
    let _ = GRAPHICS.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// The window opened.
pub fn window_opened() {
    let _ = WINDOW.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// The account as last saved went to the window.
pub fn cached_shown() {
    let _ = CACHED.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// The window draws: its first frame.
pub fn first_frame() {
    let _ = FRAME.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// A window's first frame was handed to the screen.
pub fn presented() {
    // Said from another thread, its beginning may come after its end.
    first_frame();
    seen(&PRESENTED);
}

/// Whether the window drew once, so nothing need listen for it.
pub fn drew() -> bool {
    FRAME.load(Ordering::Relaxed) != u64::MAX
}

/// The open chat has messages to show, from the disk or from Discord.
pub fn chat_shown() {
    seen(&CHAT);
}

/// Notes the first time of `mark`, and logs both once both came.
fn seen(mark: &AtomicU64) {
    if mark
        .compare_exchange(u64::MAX, now(), Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let at = |mark: &AtomicU64| {
        let at = mark.load(Ordering::SeqCst);
        (at != u64::MAX).then_some(at)
    };
    if at(&PRESENTED).is_some() && at(&CHAT).is_some() && !SEEN.swap(true, Ordering::Relaxed) {
        let line = seen_line(&Seen {
            settings: at(&SETTINGS),
            fonts: at(&FONTS),
            graphics: at(&GRAPHICS),
            window: at(&WINDOW),
            frame: at(&FRAME),
            presented: at(&PRESENTED),
            restored: at(&CACHED),
            chat: at(&CHAT),
        });
        tracing::info!("{line}");
    }
}

/// The start's steps, in milliseconds from the process's start; none for one
/// that didn't happen.
#[derive(Default)]
struct Seen {
    settings: Option<u64>,
    fonts: Option<u64>,
    graphics: Option<u64>,
    window: Option<u64>,
    frame: Option<u64>,
    presented: Option<u64>,
    restored: Option<u64>,
    chat: Option<u64>,
}

/// `scripts/weight-history.ps1` reads `first frame` from it.
fn seen_line(seen: &Seen) -> String {
    let at = |mark: Option<u64>| mark.map_or_else(|| "-".to_owned(), |at| at.to_string());
    format!(
        "startup: settings {} ms | fonts {} | graphics {} | window {} | first frame {} | \
         presented {} | session restored {} | chat shown {}",
        at(seen.settings),
        at(seen.fonts),
        at(seen.graphics),
        at(seen.window),
        at(seen.frame),
        at(seen.presented),
        at(seen.restored),
        at(seen.chat)
    )
}

/// Connecting to the gateway began.
pub(crate) fn connecting() {
    *lock() = Some(Connecting {
        began: now(),
        ..Default::default()
    });
}

/// The gateway's socket opened.
pub(crate) fn opened() {
    if let Some(connecting) = lock().as_mut() {
        connecting.opened = Some(now());
    }
}

/// HELLO came.
pub(crate) fn hello() {
    if let Some(connecting) = lock().as_mut() {
        connecting.hello = Some(now());
    }
}

/// READY came, `wire` bytes as sent and `json` once decompressed.
pub(crate) fn ready(wire: u64, json: u64) {
    if let Some(connecting) = lock().as_mut() {
        connecting.ready = Some(now());
        connecting.wire = wire;
        connecting.json = json;
    }
}

/// Of READY's `servers`, how many were partial.
pub(crate) fn servers(partial: usize, servers: usize) {
    if let Some(connecting) = lock().as_mut() {
        connecting.partial = partial;
        connecting.servers = servers;
    }
}

/// The first snapshot after READY went out: logs the line.
pub(crate) fn published() {
    let Some(connecting) = lock().take() else {
        return;
    };
    let published = now();
    let first = !LOGGED.swap(true, Ordering::Relaxed);
    let line = line(connecting, published, first);
    tracing::info!("{line}");
}

fn line(connecting: Connecting, published: u64, first: bool) -> String {
    let base = if first { 0 } else { connecting.began };
    let at = |time: Option<u64>| {
        time.map_or_else(
            || "-".to_owned(),
            |time| {
                let time = time.saturating_sub(base);
                if first {
                    time.to_string()
                } else {
                    format!("+{time}")
                }
            },
        )
    };
    let kb = |bytes: u64| bytes.div_ceil(1024);
    let ready = format!(
        "READY {} ms ({} KB wire, {} KB json, {} of {} servers partial)",
        at(connecting.ready),
        kb(connecting.wire),
        kb(connecting.json),
        connecting.partial,
        connecting.servers
    );
    let gateway = format!(
        "gateway connect {} | hello {} | {ready} | first snapshot published {}",
        at(connecting.opened),
        at(connecting.hello),
        at(Some(published)),
    );
    if !first {
        return format!("reconnect: {gateway}");
    }
    let mark = |value: &AtomicU64| {
        let value = value.load(Ordering::Relaxed);
        (value != u64::MAX).then_some(value)
    };
    format!(
        "startup: window {} ms | cached snapshot shown {} | {gateway}",
        at(mark(&WINDOW)),
        at(mark(&CACHED)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_the_window_drew_and_the_chat_showed() {
        assert_eq!(
            seen_line(&Seen {
                settings: Some(60),
                fonts: Some(40),
                graphics: Some(110),
                window: Some(120),
                frame: Some(180),
                presented: Some(190),
                restored: Some(150),
                chat: Some(240),
            }),
            "startup: settings 60 ms | fonts 40 | graphics 110 | window 120 | first frame 180 | \
             presented 190 | session restored 150 | chat shown 240"
        );
        assert_eq!(
            seen_line(&Seen {
                frame: Some(180),
                ..Seen::default()
            }),
            "startup: settings - ms | fonts - | graphics - | window - | first frame 180 | \
             presented - | session restored - | chat shown -"
        );
        first_frame();
        assert!(drew(), "nothing listens for frames from here on");
    }

    #[test]
    fn says_each_step_once_it_happened() {
        let connecting = Connecting {
            began: 100,
            opened: Some(300),
            hello: Some(350),
            ready: Some(900),
            wire: 40 * 1024,
            json: 300 * 1024,
            partial: 30,
            servers: 31,
        };
        let later = line(connecting, 950, false);
        assert_eq!(
            later,
            "reconnect: gateway connect +200 | hello +250 | READY +800 ms (40 KB wire, \
             300 KB json, 30 of 31 servers partial) | first snapshot published +850"
        );
        let first = line(
            Connecting {
                hello: None,
                ..connecting
            },
            950,
            true,
        );
        assert!(first.starts_with("startup: window "), "{first}");
        assert!(first.contains("hello - | READY 900 ms"), "{first}");
    }
}
