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
//! with `card … | device …` before `graphics` where a thread made those ahead:
//! the graphics card found and its device made, so what's left of `graphics` is
//! compiling the shaders.
//!
//! `settings` is when the window had read its own and could be made, `fonts` and
//! `graphics` when their threads were done (`-` on the processor), `first frame`
//! when the window began to draw it, `presented` when it was handed to the
//! screen, and `session restored` when the account as last saved went to the
//! window (`-` when there was none before the chat). A start on the preview has
//! no chat to wait for ([`no_chat`]): its line goes with the first frame, with
//! `chat shown -`.
//!
//! Times are from the process's start ([`begin`]). Each later IDENTIFY
//! logs a `reconnect:` line, its times from when it began connecting.
//!
//! Settings › Performance shows the same marks as steps ([`report`]).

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
/// Of `GRAPHICS`: the adapters found, and the device made.
static CARD: AtomicU64 = AtomicU64::new(u64::MAX);
static DEVICE: AtomicU64 = AtomicU64::new(u64::MAX);
static CHAT: AtomicU64 = AtomicU64::new(u64::MAX);
/// This start opens the preview: no chat is waited for.
static NO_CHAT: AtomicBool = AtomicBool::new(false);
/// Settings sync, when it's on, had looked in its folder.
static SYNCED: AtomicU64 = AtomicU64::new(u64::MAX);
/// It started in the tray: its window opens when it's asked for.
static TRAY: AtomicBool = AtomicBool::new(false);
/// The first connection, and when its snapshot was out.
static FIRST: OnceLock<(Connecting, u64)> = OnceLock::new();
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

/// Settings sync looked in its folder, before the settings were read.
pub fn settings_synced() {
    let _ = SYNCED.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// BACKCORD starts in the tray, with no window yet.
pub fn in_tray() {
    TRAY.store(true, Ordering::Relaxed);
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

/// Of [`graphics_ready`]'s work, the graphics card was found.
pub fn card_found() {
    let _ = CARD.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
}

/// Its device was made, and its pipelines are begun.
pub fn device_made() {
    let _ = DEVICE.compare_exchange(u64::MAX, now(), Ordering::Relaxed, Ordering::Relaxed);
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

/// The preview opened, whose messages come from nowhere: the line of what was
/// seen doesn't wait for a chat.
pub fn no_chat() {
    NO_CHAT.store(true, Ordering::SeqCst);
    log_seen();
}

/// Whether all that a start's line waits for came.
fn all_seen(presented: bool, chat: bool, no_chat: bool) -> bool {
    presented && (chat || no_chat)
}

/// Notes the first time of `mark`, and logs the line once all it waits for
/// came.
fn seen(mark: &AtomicU64) {
    if mark
        .compare_exchange(u64::MAX, now(), Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    log_seen();
}

fn log_seen() {
    let at = |mark: &AtomicU64| {
        let at = mark.load(Ordering::SeqCst);
        (at != u64::MAX).then_some(at)
    };
    let ready = all_seen(
        at(&PRESENTED).is_some(),
        at(&CHAT).is_some(),
        NO_CHAT.load(Ordering::SeqCst),
    );
    if ready && !SEEN.swap(true, Ordering::Relaxed) {
        let line = seen_line(&Seen {
            settings: at(&SETTINGS),
            fonts: at(&FONTS),
            card: at(&CARD),
            device: at(&DEVICE),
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
    /// Two steps on the way to `graphics`, said only where they happened.
    card: Option<u64>,
    device: Option<u64>,
    graphics: Option<u64>,
    window: Option<u64>,
    frame: Option<u64>,
    presented: Option<u64>,
    restored: Option<u64>,
    chat: Option<u64>,
}

/// `scripts/weight-history.ps1` and `scripts/check-weight.ps1` read `first frame`
/// from it, the latter `settings` and `graphics` too.
fn seen_line(seen: &Seen) -> String {
    let at = |mark: Option<u64>| mark.map_or_else(|| "-".to_owned(), |at| at.to_string());
    let step =
        |name, mark: Option<u64>| mark.map_or_else(String::new, |at| format!(" | {name} {at}"));
    format!(
        "startup: settings {} ms | fonts {}{}{} | graphics {} | window {} | first frame {} | \
         presented {} | session restored {} | chat shown {}",
        at(seen.settings),
        at(seen.fonts),
        step("card", seen.card),
        step("device", seen.device),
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
    if first {
        let _ = FIRST.set((connecting, published));
    }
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
    format!(
        "startup: window {} ms | cached snapshot shown {} | {gateway}",
        at(mark(&WINDOW)),
        at(mark(&CACHED)),
    )
}

fn mark(value: &AtomicU64) -> Option<u64> {
    let value = value.load(Ordering::Relaxed);
    (value != u64::MAX).then_some(value)
}

/// What a start spends time on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Settings sync's folder.
    Sync,
    Settings,
    /// Beside the others, on threads of their own.
    Fonts,
    Graphics,
    Window,
    FirstFrame,
    /// The account as last saved went to the window.
    Saved,
    /// The open chat had messages to show.
    Chat,
    /// To Discord's gateway: its socket, its HELLO, the account, and the
    /// servers made ready to show.
    Connect,
    Hello,
    Account,
    Servers,
}

/// One part of the start, in milliseconds from the process's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub part: Part,
    /// None for one only known for when it was done.
    pub from: Option<u64>,
    pub to: u64,
}

/// What comes later than this isn't the start's: a chat opened, or an account
/// signed in to, by hand.
const START_LASTS: u64 = 60_000;

/// What this start spent its time on, in the order it was done. What didn't
/// happen, or hasn't yet, isn't there.
pub fn report() -> Vec<Step> {
    let window = |value: &AtomicU64| mark(value).filter(|_| !TRAY.load(Ordering::Relaxed));
    steps(
        &Seen {
            settings: mark(&SETTINGS),
            fonts: mark(&FONTS),
            card: mark(&CARD),
            device: mark(&DEVICE),
            graphics: mark(&GRAPHICS),
            window: window(&WINDOW),
            frame: window(&FRAME),
            presented: window(&PRESENTED),
            restored: mark(&CACHED),
            chat: mark(&CHAT),
        },
        mark(&SYNCED),
        FIRST.get().copied(),
    )
}

fn steps(seen: &Seen, synced: Option<u64>, first: Option<(Connecting, u64)>) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut add = |part, from: Option<u64>, to: Option<u64>| {
        if let Some(to) = to.filter(|to| *to <= START_LASTS) {
            // Marks of two threads may be a moment out of order.
            let from = from.map(|from| from.min(to));
            steps.push(Step { part, from, to });
        }
    };
    add(Part::Sync, Some(0), synced);
    add(Part::Settings, synced.or(Some(0)), seen.settings);
    add(Part::Fonts, None, seen.fonts);
    add(Part::Graphics, None, seen.graphics);
    add(Part::Window, seen.settings, seen.window);
    add(Part::FirstFrame, seen.window, seen.presented.or(seen.frame));
    add(Part::Saved, None, seen.restored);
    add(Part::Chat, None, seen.chat);
    if let Some((connecting, published)) = first {
        add(Part::Connect, Some(connecting.began), connecting.opened);
        add(Part::Hello, connecting.opened, connecting.hello);
        add(Part::Account, connecting.hello, connecting.ready);
        add(Part::Servers, connecting.ready, Some(published));
    }
    steps.sort_by_key(|step| step.to);
    steps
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
                ..Seen::default()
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
        // The graphics card's own steps, where they were made ahead.
        assert_eq!(
            seen_line(&Seen {
                card: Some(70),
                device: Some(90),
                graphics: Some(110),
                ..Seen::default()
            }),
            "startup: settings - ms | fonts - | card 70 | device 90 | graphics 110 | window - | \
             first frame - | presented - | session restored - | chat shown -"
        );
        first_frame();
        assert!(drew(), "nothing listens for frames from here on");
    }

    #[test]
    fn a_preview_waits_for_no_chat() {
        assert!(!all_seen(true, false, false), "a chat may still come");
        assert!(all_seen(true, true, false));
        assert!(all_seen(true, false, true), "the preview's");
        assert!(!all_seen(false, false, true), "nothing drawn yet");
        assert!(!all_seen(false, true, false));
        // As the preview opens, whether before the first frame or after it.
        no_chat();
        assert!(!SEEN.load(Ordering::Relaxed), "nothing drawn yet");
        presented();
        assert!(SEEN.load(Ordering::Relaxed), "the line went");
    }

    #[test]
    fn the_report_has_each_part_that_happened_in_its_order() {
        let step = |part, from, to| Step { part, from, to };
        let seen = Seen {
            settings: Some(60),
            fonts: Some(40),
            window: Some(120),
            frame: Some(180),
            presented: Some(190),
            // Opened by hand, long after.
            chat: Some(START_LASTS + 1),
            ..Seen::default()
        };
        let connecting = Connecting {
            began: 100,
            opened: Some(300),
            hello: Some(350),
            ready: Some(900),
            ..Connecting::default()
        };
        assert_eq!(
            steps(&seen, Some(20), Some((connecting, 950))),
            [
                step(Part::Sync, Some(0), 20),
                step(Part::Fonts, None, 40),
                step(Part::Settings, Some(20), 60),
                step(Part::Window, Some(60), 120),
                step(Part::FirstFrame, Some(120), 190),
                step(Part::Connect, Some(100), 300),
                step(Part::Hello, Some(300), 350),
                step(Part::Account, Some(350), 900),
                step(Part::Servers, Some(900), 950),
            ]
        );
        assert!(steps(&Seen::default(), None, None).is_empty());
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
