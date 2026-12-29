//! What the system tools of `settings/pages/system_tools_page.rs` do:
//! Command-Line Actions runs a keybind's action a later start hands over;
//! Authenticator adds, removes and copies TOTP codes; Memory Ceiling checks
//! BACKCORD's memory against its ceiling; Startup Integrity Check keeps
//! `layout.json`'s checked copy; VLESS Tunnel starts Xray-core before
//! Discord connects (`tunnel.rs`).

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use backcord_core::{
    application::Action as CoreAction, authenticator, keybinds::Action, memory_ceiling,
    startup_integrity, vless_tunnel,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::ctx::{Cx, Request};
use crate::layout::Prefs;
use crate::settings::system_tools_page::{self as plugins, SystemTools};

/// What their dialogs say, for the moment only.
pub const TOTP_SAID: &str = "~totp_said";
pub const MEMORY_SAID: &str = "~memory_said";
pub const INTEGRITY_SAID: &str = "~integrity_said";
pub const VLESS_SAID: &str = "~vless_said";

/// The settings file the integrity check keeps a copy of.
const LAYOUT: &str = "layout.json";

/// How a later start's command reaches the running BACKCORD: as a link
/// under this, the action's name after it. Only BACKCORD's own flags make
/// one; a link handed from outside is never read as one.
pub const ACTION_LINK: &str = "backcord:action/";

/// Command-Line Actions' flags, as its dialog lists them.
pub const CLI_FLAGS: [(&str, &str); 7] = [
    ("--toggle-mic", "Mute or unmute the microphone"),
    ("--toggle-deafen", "Deafen or undeafen"),
    (
        "--toggle-vad",
        "Switch between push to talk and voice activity",
    ),
    ("--disconnect", "Leave the call"),
    ("--toggle-camera", "Turn the camera on or off in a call"),
    ("--show", "Bring the window to the front"),
    ("--run-shortcut NAME", "Run any keybind's action"),
];

#[derive(Clone, Debug)]
pub enum Event {
    /// Words to the clipboard.
    Copy(String),
    /// Authenticator: the key typed added, or one removed; its clock.
    TotpAdd,
    TotpRemove(usize),
    Tick,
    /// Memory Ceiling's check.
    MemoryCheck,
    /// Startup Integrity Check's Copy Now, and what came of a copy.
    IntegrityBackup,
    Copied(String),
    /// A command a start handed over (`ACTION_LINK`).
    Run(String),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Memory Ceiling told once that the peak went past the ceiling.
    peak_told: bool,
}

fn on(prefs: &Prefs, plugin: SystemTools) -> bool {
    plugins::is_on(prefs, plugin)
}

fn say(prefs: &mut Prefs, key: &str, words: String) {
    prefs.mq11_text.insert(key.to_owned(), words);
}

/// The ceiling, in MB: `--peak-mb`'s for this run, or Memory Ceiling's.
pub fn ceiling_mb(prefs: &Prefs) -> Option<u64> {
    memory_ceiling::cli_ceiling().or_else(|| {
        on(prefs, SystemTools::MemoryCeiling)
            .then(|| {
                plugins::text_of(prefs, plugins::MEMORY_MB)
                    .trim()
                    .parse()
                    .ok()
            })
            .flatten()
            .filter(|mb: &u64| *mb > 0)
    })
}

/// Whether a hard ceiling was set this run, so it's lifted only then.
static HARD_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets the hard ceiling as Memory Ceiling asks, or lifts one set.
pub fn apply_ceiling(prefs: &Prefs) {
    CEILING_TYPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    set_ceiling(hard_mb(prefs));
}

/// Counts the changes to the ceiling, so one typed is set only if it's the
/// last.
static CEILING_TYPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How long a ceiling being typed stays as it is before it's set.
const CEILING_SETTLES: Duration = Duration::from_millis(1500);

/// As [`apply_ceiling`], once the typing stops: "2000" passes through 200,
/// a ceiling BACKCORD may be over already.
pub fn settle_ceiling(prefs: &Prefs) {
    use std::sync::atomic::Ordering;
    let typed = CEILING_TYPED.fetch_add(1, Ordering::Relaxed) + 1;
    let wanted = hard_mb(prefs);
    if wanted.is_none() && !HARD_SET.load(Ordering::Relaxed) {
        return;
    }
    backcord_core::backcord_discord::threads::on_its_own("backcord-ceiling", move || {
        std::thread::sleep(CEILING_SETTLES);
        if CEILING_TYPED.load(Ordering::Relaxed) == typed {
            set_ceiling(wanted);
        }
    });
}

/// The hard ceiling Memory Ceiling asks for, in MB.
fn hard_mb(prefs: &Prefs) -> Option<u64> {
    ceiling_mb(prefs).filter(|_| {
        on(prefs, SystemTools::MemoryCeiling)
            && plugins::text_of(prefs, plugins::MEMORY_HARD) == "on"
    })
}

fn set_ceiling(wanted: Option<u64>) {
    use std::sync::atomic::Ordering;
    match wanted {
        Some(mb) => match memory_ceiling::hard_ceiling(Some(mb.saturating_mul(1024 * 1024))) {
            Ok(()) => HARD_SET.store(true, Ordering::Relaxed),
            Err(error) => tracing::info!(%error, "Memory Ceiling: no hard ceiling"),
        },
        None if HARD_SET.swap(false, Ordering::Relaxed) => {
            if let Err(error) = memory_ceiling::hard_ceiling(None) {
                tracing::warn!(%error, "Memory Ceiling: could not lift the hard ceiling");
            }
        }
        None => {}
    }
}

/// As the window opens, before Discord connects: the integrity check's
/// copy made, with what comes of it, the memory ceiling set, and VLESS
/// Tunnel made ready to open when it's on, or why it can't be.
pub fn start(
    root: &Path,
    prefs: &mut Prefs,
) -> (Option<Result<vless_tunnel::Opening, String>>, Task<Message>) {
    if crate::chatwin::is_child() {
        return (None, Task::none());
    }
    let copied = if on(prefs, SystemTools::Integrity) {
        copy_settings(root, prefs)
    } else {
        Task::none()
    };
    apply_ceiling(prefs);
    // Connect directly, on the banner of a tunnel that didn't start.
    if !on(prefs, SystemTools::VlessTunnel) || backcord_core::discord::direct() {
        return (None, copied);
    }
    let opening = vless_tunnel::Opening::new(
        plugins::text_of(prefs, plugins::VLESS_LINK),
        plugins::text_of(prefs, plugins::VLESS_PORT),
        plugins::text_of(prefs, plugins::VLESS_XRAY),
    );
    match &opening {
        Ok(_) => say(prefs, VLESS_SAID, tr("Xray is starting…").to_owned()),
        Err(error) => tunnel_opened(prefs, &Err(error.clone())),
    }
    (Some(opening), copied)
}

/// What came of VLESS Tunnel's start, for its dialog.
pub fn tunnel_opened(prefs: &mut Prefs, opened: &Result<(), String>) {
    let said = match opened {
        Ok(()) => tr("Xray is running; Discord goes through it.").to_owned(),
        Err(error) => {
            tracing::warn!(%error, "VLESS Tunnel didn't start");
            t(format!("Xray didn't start: {error}"))
        }
    };
    say(prefs, VLESS_SAID, said);
}

/// Held while a copy of the settings is made, so one at a time is.
static COPYING: Mutex<()> = Mutex::new(());
/// The data folders whose check was turned off, whose copies made since go.
static OFF: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn off() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    OFF.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes the integrity check's copy on a thread of its own, which starts at
/// once: writing the settings first, reading them back and writing the copy
/// can wait on a busy disk. Its words come as [`Event::Copied`].
fn copy_settings(root: &Path, prefs: &mut Prefs) -> Task<Message> {
    off().remove(root);
    say(prefs, INTEGRITY_SAID, tr("Making a copy…").to_owned());
    let root = root.to_owned();
    let (done, said) = tokio::sync::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("backcord-integrity".into())
        .spawn(move || {
            drop(done.send(integrity_backup(&root)));
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no copy of the settings now");
        say(prefs, INTEGRITY_SAID, t(error.to_string()));
        return Task::none();
    }
    Task::perform(said, |said| {
        said.map_or(Message::Nothing, |said| {
            Message::SystemTools(Event::Copied(said))
        })
    })
}

/// [`copy_settings`] as the check is turned on.
pub fn copy_now(app: &mut App) -> Task<Message> {
    copy_settings(app.client.root(), &mut app.layout.prefs)
}

fn integrity_backup(root: &Path) -> String {
    let _one = COPYING.lock().unwrap_or_else(PoisonError::into_inner);
    if off().contains(root) {
        return String::new();
    }
    crate::layout::flush(root);
    // The copy has no secret in the clear that the file can be without.
    crate::layout::seal_kept(root);
    let copied = startup_integrity::back_up(root, LAYOUT);
    // Turned off meanwhile: the copy's being there would say it's on.
    if off().contains(root) {
        startup_integrity::forget(root, LAYOUT);
        return String::new();
    }
    match copied {
        Ok(sum) => t(format!(
            "Copy made at {}, SHA-256 {}…",
            chrono::Local::now().format("%H:%M"),
            &sum[..16]
        )),
        Err(error) => t(error),
    }
}

/// Waits for a copy being made, as BACKCORD ends, so it's whole.
pub fn finish_copy() {
    drop(COPYING.lock().unwrap_or_else(PoisonError::into_inner));
}

/// A switch turned: the integrity check's copy made or deleted, the
/// memory ceiling set or lifted.
pub fn switched(cx: &mut Cx<'_>, plugin: SystemTools, on: bool) {
    match plugin {
        SystemTools::Integrity => {
            if on {
                cx.request(Request::CopySettings);
                return;
            }
            let root = cx.client.root().to_owned();
            off().insert(root.clone());
            startup_integrity::forget(&root, LAYOUT);
            say(&mut cx.layout.prefs, INTEGRITY_SAID, String::new());
        }
        SystemTools::MemoryCeiling => apply_ceiling(&cx.layout.prefs),
        SystemTools::CliActions | SystemTools::Authenticator | SystemTools::VlessTunnel => {}
    }
}

/// Authenticator's clock while its dialog shows, and Memory Ceiling's check
/// while there's a ceiling.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    let dialog = app
        .win
        .settings
        .get()
        .and_then(|settings| settings.system_tools_extra());
    if app.window_shows()
        && on(prefs, SystemTools::Authenticator)
        && dialog
            == Some(crate::settings::Extra::SystemTools(
                SystemTools::Authenticator,
            ))
    {
        subscriptions.push(
            iced::time::every(Duration::from_secs(1)).map(|_| Message::SystemTools(Event::Tick)),
        );
    }
    if let Some(ceiling) = ceiling_mb(prefs).filter(|_| !crate::chatwin::is_child()) {
        let checks = iced::time::every(Duration::from_secs(5));
        subscriptions.push(if check_shown(app).is_some() {
            // Its dialog shows the memory as it is now.
            checks.map(|_| Message::SystemTools(Event::MemoryCheck))
        } else {
            checks.with(ceiling).filter_map(|(ceiling, _)| {
                /// The peak and the ceiling the window last heard of.
                static TOLD: std::sync::Mutex<Option<(u64, u64)>> = std::sync::Mutex::new(None);
                let reading = memory_ceiling::read()?;
                let now = memory_ceiling::megabytes(reading.now);
                let peak = memory_ceiling::megabytes(reading.peak);
                let mut told = TOLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                memory_news(now, peak, ceiling, &mut told)
                    .then_some(Message::SystemTools(Event::MemoryCheck))
            })
        });
    }
    subscriptions
}

/// Memory Ceiling's check, while Settings show what it says.
pub fn check_shown(app: &App) -> Option<Message> {
    let shows = app.window_shows() && app.win.settings.is_open();
    let ceiling = ceiling_mb(&app.layout.prefs).filter(|_| !crate::chatwin::is_child());
    (shows && ceiling.is_some()).then_some(Message::SystemTools(Event::MemoryCheck))
}

/// Whether Memory Ceiling's check has something to do: memory over the
/// ceiling to hand back, or a peak or a ceiling other than those `told`,
/// which it then is. Otherwise the window isn't built again for it.
fn memory_news(now: u64, peak: u64, ceiling: u64, told: &mut Option<(u64, u64)>) -> bool {
    told.replace((peak, ceiling)) != Some((peak, ceiling)) || now > ceiling
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        // An Authenticator's code.
        Event::Copy(words) => crate::copy_secret(words),
        Event::Tick => Task::none(),
        Event::TotpAdd => {
            let prefs = &mut app.layout.prefs;
            let there = prefs.mq11_text.get_mut(plugins::TOTP_KEYS);
            if !crate::layout::reads(app.client.root(), plugins::TOTP_KEYS, there) {
                say(prefs, TOTP_SAID, tr(crate::layout::SEALED).to_owned());
                return app.sync();
            }
            let name = plugins::text_of(prefs, plugins::TOTP_NAME).to_owned();
            let secret = plugins::text_of(prefs, plugins::TOTP_SECRET).to_owned();
            match authenticator::Key::new(&name, &secret) {
                Some(key) => {
                    let mut keys = authenticator::keys(plugins::text_of(prefs, plugins::TOTP_KEYS));
                    keys.push(key);
                    say(prefs, plugins::TOTP_KEYS, authenticator::kept(&keys));
                    say(prefs, plugins::TOTP_NAME, String::new());
                    say(prefs, plugins::TOTP_SECRET, String::new());
                    say(prefs, TOTP_SAID, String::new());
                    plugins::keep_text(app.client.root(), &app.layout.prefs);
                }
                None => say(
                    prefs,
                    TOTP_SAID,
                    tr("That isn't a key: paste the setup key in letters A-Z and digits 2-7, or an otpauth://totp link.").to_owned(),
                ),
            }
            app.sync()
        }
        Event::TotpRemove(index) => {
            let prefs = &mut app.layout.prefs;
            let mut keys = authenticator::keys(plugins::text_of(prefs, plugins::TOTP_KEYS));
            if index < keys.len() {
                keys.remove(index);
                say(prefs, plugins::TOTP_KEYS, authenticator::kept(&keys));
                plugins::keep_text(app.client.root(), &app.layout.prefs);
            }
            app.sync()
        }
        Event::MemoryCheck => {
            let Some(ceiling) = ceiling_mb(&app.layout.prefs) else {
                return Task::none();
            };
            let Some(reading) = memory_ceiling::read() else {
                return Task::none();
            };
            let now = memory_ceiling::megabytes(reading.now);
            let peak = memory_ceiling::megabytes(reading.peak);
            if now > ceiling {
                backcord_core::memory::trim();
            }
            let said = if peak > ceiling {
                t(format!(
                    "The peak, {peak} MB, went past the ceiling of {ceiling} MB."
                ))
            } else {
                t(format!(
                    "The peak, {peak} MB, is under the ceiling of {ceiling} MB."
                ))
            };
            say(&mut app.layout.prefs, MEMORY_SAID, said);
            if peak > ceiling && !app.system_tools.peak_told {
                app.system_tools.peak_told = true;
                app.client.dispatch(CoreAction::Notice(t(format!(
                    "BACKCORD's memory peaked at {peak} MB, over its ceiling of {ceiling} MB."
                ))));
                return app.sync();
            }
            Task::none()
        }
        Event::IntegrityBackup => {
            if !on(&app.layout.prefs, SystemTools::Integrity) {
                return Task::none();
            }
            let copied = copy_now(app);
            Task::batch([copied, app.sync()])
        }
        Event::Copied(said) => {
            if on(&app.layout.prefs, SystemTools::Integrity) {
                say(&mut app.layout.prefs, INTEGRITY_SAID, said);
            }
            Task::none()
        }
        Event::Run(link) => run(app, &link),
    }
}

/// Whether `link` is a command, not a place to open.
pub fn is_action(link: &str) -> bool {
    link.starts_with(ACTION_LINK)
}

/// The keybind action a command names: its own name, as `toggle_mute`
/// or `toggle-mute`.
pub fn action_named(name: &str) -> Option<Action> {
    let name = name.trim().replace('-', "_").to_ascii_lowercase();
    let action: Action = serde_json::from_value(serde_json::Value::String(name)).ok()?;
    (action != Action::Unassigned && !action.holds()).then_some(action)
}

/// Runs a command a start handed over, while Command-Line Actions is on.
fn run(app: &mut App, link: &str) -> Task<Message> {
    if !on(&app.layout.prefs, SystemTools::CliActions) {
        tracing::info!("a command came from the command line; Command-Line Actions is off");
        return Task::none();
    }
    let Some(action) = link.strip_prefix(ACTION_LINK).and_then(action_named) else {
        tracing::warn!("the command line named no action BACKCORD has");
        return Task::none();
    };
    tracing::info!(?action, "running a command from the command line");
    crate::keybinds::run_action(app, action)
}

/// A command handed to this start: taken out of the link to open, and
/// run once the window has settled.
pub fn take_start_action(app: &mut App) -> Task<Message> {
    match app.shell.pending_link.take_if(|link| is_action(link)) {
        Some(link) => crate::after(
            Duration::from_secs(3),
            Message::SystemTools(Event::Run(link)),
        ),
        None => Task::none(),
    }
}

/// `--repair`: puts `layout.json`'s checked copy back in `root`, with App
/// Lock as it is now.
pub fn repair(root: &Path) -> Result<(), String> {
    let lock = &backcord_core::app_lock_file::KEYS;
    startup_integrity::repair(root, LAYOUT, lock, &[backcord_core::layout_file::LAST])
}

#[cfg(test)]
mod tests {
    use super::memory_news;

    #[test]
    fn memory_under_its_ceiling_wakes_the_window_only_for_a_new_peak() {
        let mut told = None;
        assert!(memory_news(200, 300, 500, &mut told), "the first");
        assert!(!memory_news(250, 300, 500, &mut told));
        assert!(memory_news(310, 310, 500, &mut told), "a new peak");
        assert!(!memory_news(200, 310, 500, &mut told));
        assert!(memory_news(200, 310, 250, &mut told), "another ceiling");
        assert!(memory_news(260, 310, 250, &mut told));
        assert!(memory_news(260, 310, 250, &mut told), "still over it");
    }
}
