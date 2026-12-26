//! Headless Mode (`outside_window`): `backcord --headless` runs BACKCORD without a
//! window, for a server that stays on: the saved session connects, custom
//! (Luau) plug-ins and the core's automations run, and so do the IRC
//! Bridge and the Folder Mirror when they're on. An optional web panel on
//! this machine shows how it's doing and sends messages. It needs no
//! display. Off unless turned on, in Plugins or with
//! `backcord cli enable headless`.

use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, bail};
use serde::Serialize;
use tokio::sync::{
    Notify,
    mpsc::{UnboundedReceiver, unbounded_channel},
};

use crate::{
    app_lock_file,
    application::{Action, AppState, Application, Effect, ServerWipeInput, WipeInput},
    backend::Backend,
    chat::Event,
    folder_mirror, irc_bridge,
    outside_window_prefs::{self, OutsideWindowPrefs},
    runtime::BackgroundRuntime,
};

/// The flag that starts it, and the one that opens the panel on a port.
pub const FLAG: &str = "--headless";
pub const PANEL: &str = "--panel";
/// The flag that lets the panel listen beyond this machine: it has no
/// encryption, so its key and what it shows can be read on the way.
pub const INSECURE_PANEL: &str = "--insecure-panel";
/// How long it waits before connecting again after the session ended.
const AGAIN: Duration = Duration::from_secs(30);

/// What the command line asked of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub panel: Option<u16>,
    pub insecure_panel: bool,
}

/// Takes `--headless`, `--panel PORT` and `--insecure-panel` out of
/// `arguments`: none without `--headless`.
pub fn take(arguments: &mut Vec<String>) -> Result<Option<Asked>, String> {
    let Some(at) = arguments.iter().position(|argument| argument == FLAG) else {
        return Ok(None);
    };
    arguments.remove(at);
    let mut asked = Asked::default();
    if let Some(at) = arguments
        .iter()
        .position(|argument| argument == INSECURE_PANEL)
    {
        arguments.remove(at);
        asked.insecure_panel = true;
    }
    if let Some(at) = arguments.iter().position(|argument| argument == PANEL) {
        let port = arguments
            .get(at + 1)
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port > 0)
            .ok_or("--panel takes a port from 1 to 65535")?;
        arguments.drain(at..at + 2);
        asked.panel = Some(port);
    }
    Ok(Some(asked))
}

/// How the headless BACKCORD is doing, as the panel shows it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub started: String,
    pub online: bool,
    pub account: String,
    pub rooms: usize,
    pub events: u64,
    pub notice: String,
    pub irc: String,
    pub mirror: String,
    /// Bulk Actions' deletions of the account's own messages, which go on
    /// here from where the window left them; none while there's no run.
    pub delete_dms: Option<Deletion>,
    pub delete_in_servers: Option<Deletion>,
}

/// One of the deletions the panel shows and stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleting {
    Dms,
    InServers,
}

impl Deleting {
    /// The action its Stop is, the same as the window's.
    fn stop(self) -> Action {
        match self {
            Self::Dms => Action::WipeDms(WipeInput::Stop),
            Self::InServers => Action::WipeServers(ServerWipeInput::Stop),
        }
    }
}

/// How far a deletion is, in chats or servers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Deletion {
    pub total: usize,
    pub done: usize,
    pub deleted: u32,
    /// Asked to stop, which it does after the message going on.
    pub stopping: bool,
    pub ended: bool,
    /// Why it stopped early, with some left to go on with.
    pub error: Option<String>,
}

impl Deletion {
    /// Whether there's something to stop: a run going on, or one paused.
    pub fn stops(&self) -> bool {
        !self.stopping && (!self.ended || self.error.is_some())
    }
}

impl Status {
    /// Takes in how the session is.
    fn show(&mut self, state: &AppState) {
        self.online = state.online;
        self.account = state
            .account_name
            .clone()
            .or_else(|| state.account_username.clone())
            .unwrap_or_default();
        self.rooms = state.rooms.len();
        self.notice = state.notice.clone().unwrap_or_default();
        self.delete_dms = state.wipe_dms.as_ref().map(|run| Deletion {
            total: run.total,
            done: run.done,
            deleted: run.deleted,
            stopping: run.stopping,
            ended: run.ended,
            error: run.error.clone(),
        });
        self.delete_in_servers = state.wipe_servers.run.as_ref().map(|run| Deletion {
            total: run.total,
            done: run.done,
            deleted: run.deleted,
            stopping: run.stopping,
            ended: run.ended,
            error: run.error.clone(),
        });
    }

    /// Whether a deletion is going on.
    fn deletes(&self) -> bool {
        [&self.delete_dms, &self.delete_in_servers]
            .into_iter()
            .flatten()
            .any(|run| !run.ended)
    }
}

/// The panel's address: 127.0.0.1 unless the setting names another.
pub fn panel_address(prefs: &OutsideWindowPrefs, port: Option<u16>) -> Option<SocketAddr> {
    let port = port.or_else(|| {
        prefs
            .text(outside_window_prefs::PANEL_PORT)
            .trim()
            .parse()
            .ok()
    })?;
    let ip: IpAddr = prefs
        .text(outside_window_prefs::PANEL_BIND)
        .trim()
        .parse()
        .unwrap_or(IpAddr::from([127, 0, 0, 1]));
    (port > 0).then_some(SocketAddr::new(ip, port))
}

/// Why the panel can't listen at `address`: beyond this machine, only with
/// [`INSECURE_PANEL`].
fn panel_refusal(address: SocketAddr, asked: &Asked) -> Option<String> {
    if address.ip().is_loopback() || asked.insecure_panel {
        return None;
    }
    let port = address.port();
    Some(format!(
        "the panel has no encryption, so it doesn't listen on {address}. Leave its address empty and reach it through SSH (ssh -L {port}:127.0.0.1:{port} this-machine), or add {INSECURE_PANEL} to listen there all the same"
    ))
}

/// Runs headless until Ctrl+C or the panel's Stop.
pub fn run(runtime: Arc<BackgroundRuntime>, root: PathBuf, asked: &Asked) -> anyhow::Result<()> {
    if app_lock_file::in_force(&root, &app_lock_file::usual_over(&root)).is_some() {
        bail!(app_lock_file::REFUSED);
    }
    let layout = outside_window_prefs::layout(&root);
    let prefs = OutsideWindowPrefs::of(&layout);
    if !prefs.is_on(outside_window_prefs::HEADLESS) {
        bail!(
            "Headless Mode is off: turn it on in Settings → Plugins, or run backcord cli enable headless"
        );
    }
    let panel = panel_address(&prefs, asked.panel);
    if let Some(why) = panel.and_then(|address| panel_refusal(address, asked)) {
        bail!(why);
    }
    if let Err(why) = outside_window_prefs::connect(&root, &layout) {
        bail!(why);
    }
    outside_window_prefs::keep_files_private(&layout);
    crate::security::know_secret_chats(&root, &layout);
    if !crate::chat::can_restore(&root) {
        bail!("no saved session: sign in once in BACKCORD's window on this account");
    }
    // Custom plug-ins run as they do beside the window.
    crate::plugins::start(root.clone());
    let status = Arc::new(Mutex::new(Status {
        started: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        ..Status::default()
    }));
    let stop = Arc::new(Notify::new());
    let (stop_run, stopped_runs) = unbounded_channel();
    let mut services = Vec::new();
    if prefs.is_on(outside_window_prefs::IRC) {
        irc_bridge::set_rules(prefs.text(outside_window_prefs::IRC_RULES));
        let config = irc_bridge::Config::of(
            prefs.text(outside_window_prefs::IRC_PORT),
            prefs.text(outside_window_prefs::IRC_PASSWORD),
            prefs.text(outside_window_prefs::IRC_HISTORY),
        );
        if !config.has_password() {
            eprintln!(
                "BACKCORD headless: IRC Bridge: {}",
                irc_bridge::NEEDS_PASSWORD
            );
        }
        services.push(runtime.spawn(irc_bridge::serve(config)));
    }
    if prefs.is_on(outside_window_prefs::MIRROR) {
        let folder = folder_mirror::folder(&root, prefs.text(outside_window_prefs::MIRROR_FOLDER));
        services.push(runtime.spawn(folder_mirror::run(folder)));
    }
    if let Some(address) = panel {
        let key = crate::headless_panel::key(&root).context("could not make the panel's key")?;
        eprintln!(
            "BACKCORD headless: panel on http://{address}/?key={key} (the key is in mr4-panel.key)"
        );
        if !address.ip().is_loopback() {
            eprintln!(
                "BACKCORD headless: the panel listens beyond this machine without encryption; anyone on the way can read its key"
            );
        }
        let panel = crate::headless_panel::Panel::new(status.clone(), key, stop.clone(), stop_run);
        services.push(runtime.spawn(crate::headless_panel::serve(address, Arc::new(panel))));
    }
    eprintln!("BACKCORD headless: connecting; Ctrl+C stops it.");
    let running = runtime.clone();
    runtime.block_on(async move { session(running, root, status, stop, stopped_runs).await });
    drop(services);
    Ok(())
}

/// The session's loop: the core takes in the backend's events, and its
/// commands go to the backend, as the window's client does.
async fn session(
    runtime: Arc<BackgroundRuntime>,
    root: PathBuf,
    status: Arc<Mutex<Status>>,
    stop: Arc<Notify>,
    mut stopped_runs: UnboundedReceiver<Deleting>,
) {
    let mut app = Application::default();
    app.keep_relationship_alerts_in(&root);
    let mut link = Link {
        runtime,
        root,
        backend: None,
        events: None,
    };
    let effects = app.dispatch(Action::Restore);
    link.execute(&mut app, effects);
    let mut again: Option<tokio::time::Instant> = None;
    let mut told_online = false;
    let mut told_deleting = false;
    loop {
        tokio::select! {
            event = next(&mut link.events) => match event {
                Some(event) => {
                    let effects = app.apply(event);
                    link.execute(&mut app, effects);
                    let state = &app.state;
                    if state.online && !told_online {
                        told_online = true;
                        eprintln!(
                            "BACKCORD headless: connected as {}",
                            state.account_username.as_deref().unwrap_or("?")
                        );
                    }
                    let mut shown = status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    shown.show(state);
                    shown.events += 1;
                    shown.irc = irc_bridge::status();
                    shown.mirror = folder_mirror::status();
                    if shown.deletes() && !told_deleting {
                        told_deleting = true;
                        eprintln!(
                            "BACKCORD headless: deleting your messages goes on from where it stopped. Stop it for good on the panel (--panel PORT)"
                        );
                    }
                }
                None => {
                    app.stopped();
                    link.backend = None;
                    link.events = None;
                    told_online = false;
                    status.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).online = false;
                    eprintln!("BACKCORD headless: the session ended; connecting again in 30 s");
                    again = Some(tokio::time::Instant::now() + AGAIN);
                }
            },
            () = wait(again) => {
                again = None;
                let effects = app.dispatch(Action::Restore);
                link.execute(&mut app, effects);
            }
            // Without a panel nobody asks, and this arm rests.
            Some(run) = stopped_runs.recv() => {
                let effects = app.dispatch(run.stop());
                link.execute(&mut app, effects);
                status
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .show(&app.state);
            }
            _ = tokio::signal::ctrl_c() => break,
            () = stop.notified() => break,
        }
    }
    eprintln!("BACKCORD headless: stopping");
}

async fn next(events: &mut Option<UnboundedReceiver<Event>>) -> Option<Event> {
    match events {
        Some(events) => events.recv().await,
        None => std::future::pending().await,
    }
}

async fn wait(until: Option<tokio::time::Instant>) {
    match until {
        Some(until) => tokio::time::sleep_until(until).await,
        None => std::future::pending().await,
    }
}

/// The backend and its events, as the window's client holds them.
struct Link {
    runtime: Arc<BackgroundRuntime>,
    root: PathBuf,
    backend: Option<Backend>,
    events: Option<UnboundedReceiver<Event>>,
}

impl Link {
    fn execute(&mut self, app: &mut Application, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Start(start) => {
                    let (backend, events) =
                        Backend::start(self.runtime.clone(), self.root.clone(), start);
                    self.backend = Some(backend);
                    self.events = Some(events);
                }
                Effect::Backend(command) => {
                    let result = match &self.backend {
                        Some(backend) => backend.send(command),
                        None => Err(Box::new(command)),
                    };
                    if let Err(command) = result {
                        app.backend_failed(&command);
                    }
                }
                // Nobody looks: no sounds, notifications, pages or pictures.
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_flags_are_taken_out() {
        let mut arguments = strings(&["--headless", "--panel", "8080", "--data-dir", "x"]);
        assert_eq!(
            take(&mut arguments),
            Ok(Some(Asked {
                panel: Some(8080),
                insecure_panel: false,
            }))
        );
        assert_eq!(arguments, ["--data-dir", "x"]);
        let mut arguments = strings(&["--headless", "--insecure-panel", "--panel", "8080"]);
        assert_eq!(
            take(&mut arguments),
            Ok(Some(Asked {
                panel: Some(8080),
                insecure_panel: true,
            }))
        );
        assert!(arguments.is_empty());
        let mut arguments = strings(&["--preview"]);
        assert_eq!(take(&mut arguments), Ok(None));
        assert!(take(&mut strings(&["--headless", "--panel", "nope"])).is_err());
    }

    /// It went on by itself with nothing here to show or stop it.
    #[test]
    fn a_deletion_shows_how_far_it_is_and_whether_it_stops() {
        let mut app = Application::default();
        let mut status = Status::default();
        status.show(&app.state);
        assert_eq!(status.delete_in_servers, None);
        assert!(!status.deletes());
        app.state.wipe_servers.run = Some(crate::application::ServersRun {
            total: 5,
            done: 2,
            deleted: 40,
            ..Default::default()
        });
        status.show(&app.state);
        assert!(status.deletes());
        assert!(
            status
                .delete_in_servers
                .as_ref()
                .is_some_and(Deletion::stops)
        );
        // Its Stop is the window's own.
        assert!(matches!(
            Deleting::InServers.stop(),
            Action::WipeServers(ServerWipeInput::Stop)
        ));
        assert!(matches!(
            Deleting::Dms.stop(),
            Action::WipeDms(WipeInput::Stop)
        ));
        let run = app.state.wipe_servers.run.as_mut().expect("the run");
        run.stopping = true;
        status.show(&app.state);
        let run = status.delete_in_servers.clone().expect("the run");
        assert_eq!((run.done, run.total, run.deleted), (2, 5, 40));
        assert!(run.stopping && !run.stops());
        assert_eq!(status.delete_dms, None);
    }

    #[test]
    fn it_wont_start_while_off() {
        let folder = tempfile::tempdir().expect("a folder");
        let runtime = Arc::new(BackgroundRuntime::new().expect("a runtime"));
        let error = run(runtime, folder.path().to_owned(), &Asked::default()).expect_err("off");
        assert!(error.to_string().contains("Headless Mode is off"));
    }

    #[test]
    fn it_wont_start_with_app_lock_on() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(
            folder.path().join("layout.json"),
            r#"{"app_lock":true,"app_lock_password_hash":"a","mr4_on":{"headless":true}}"#,
        )
        .expect("written");
        let runtime = Arc::new(BackgroundRuntime::new().expect("a runtime"));
        let error = run(runtime, folder.path().to_owned(), &Asked::default()).expect_err("locked");
        assert!(error.to_string().contains("App Lock is on"));
    }

    #[test]
    fn the_panel_listens_on_this_machine_unless_told() {
        let mut prefs = OutsideWindowPrefs::default();
        assert_eq!(panel_address(&prefs, None), None);
        assert_eq!(
            panel_address(&prefs, Some(9000)),
            Some("127.0.0.1:9000".parse().expect("address"))
        );
        prefs
            .text
            .insert(outside_window_prefs::PANEL_PORT.into(), "8123".into());
        prefs
            .text
            .insert(outside_window_prefs::PANEL_BIND.into(), "0.0.0.0".into());
        assert_eq!(
            panel_address(&prefs, None),
            Some("0.0.0.0:8123".parse().expect("address"))
        );
        let beyond = "0.0.0.0:8123".parse().expect("address");
        let mut asked = Asked::default();
        let why = panel_refusal(beyond, &asked).expect("refused");
        assert!(why.contains("ssh -L 8123:127.0.0.1:8123"), "{why}");
        asked.insecure_panel = true;
        assert_eq!(panel_refusal(beyond, &asked), None);
        let here = "127.0.0.1:8123".parse().expect("address");
        assert_eq!(panel_refusal(here, &Asked::default()), None);
    }
}
