//! What the plug-ins of `settings/pages/outside_window_page.rs` do in the window:
//! IRC Bridge and Folder Mirror run beside it while on, in the main window
//! alone (not in Pop Out Chat's windows, nor in the preview), and stop when
//! turned off. Scriptable Mode and Headless Mode run without the window
//! (`backcord cli`, `backcord --headless`); their switches are read there.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use backcord_core::{folder_mirror, irc_bridge, outside_window_prefs as keys};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::outside_window_page::{self as plugins, OutsideWindow};

/// Scriptable Mode's commands, as its dialog lists them.
pub const CLI_LINES: [&str; 9] = [
    "backcord cli status | whoami",
    "backcord cli guilds | dms [--jsonl]",
    "backcord cli channels GUILD_ID",
    "backcord cli read CHANNEL_ID [--limit 50] [--before ID]",
    "backcord cli send CHANNEL_ID TEXT | - [--file PATH] [--reply ID] [--silent]",
    "backcord cli watch CHANNEL_ID... [--interval 5] [--count N] [--since ID]",
    "backcord cli enable | disable cli | headless | irc | mirror",
    "backcord cli help",
    "--pretty --jsonl --data-dir PATH",
];

#[derive(Clone, Debug)]
pub enum Event {
    /// Their dialogs' clock, so what the services say shows.
    Tick,
    /// Folder Mirror's Open Folder.
    OpenMirror,
}

fn on(prefs: &Prefs, plugin: OutsideWindow) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Whether the rules were handed to the bridge this run.
static RULES_SET: AtomicBool = AtomicBool::new(false);

/// IRC Bridge's rules changed: the bridge uses them from now on.
pub fn rules_changed(prefs: &Prefs) {
    irc_bridge::set_rules(plugins::text_of(prefs, keys::IRC_RULES));
    RULES_SET.store(true, Ordering::Relaxed);
}

/// Where Folder Mirror mirrors.
pub fn mirror_folder(app: &App) -> std::path::PathBuf {
    folder_mirror::folder(
        app.client.root(),
        plugins::text_of(&app.layout.prefs, keys::MIRROR_FOLDER),
    )
}

/// How long the settings rest before a service starts with them: a port or
/// folder being typed doesn't start one at each letter.
const SETTLE: Duration = Duration::from_secs(1);

/// A service that runs until its subscription goes, saying nothing.
fn service<F>(work: F) -> impl iced::futures::Stream<Item = Message>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    iced::stream::channel(
        1,
        async move |_out: iced::futures::channel::mpsc::Sender<Message>| {
            tokio::time::sleep(SETTLE).await;
            work.await;
        },
    )
}

/// Whether the services may run in this window: the main one, with
/// Discord rather than the preview.
fn may_run(app: &App) -> bool {
    !crate::chatwin::is_child() && !app.client.state().preview
}

#[cfg(test)]
pub fn may_run_here(app: &App) -> bool {
    may_run(app)
}

/// What IRC Bridge and Folder Mirror sign in as: they read the login once,
/// so the same account's new one (a new password) starts them again too.
pub fn signed_in_as(account: String) -> (String, u64) {
    (
        account,
        backcord_core::backcord_discord::token::login_changes(),
    )
}

/// IRC Bridge and Folder Mirror while on, and their dialogs' clock.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    // They sign in as the account in the window: none before it's in, and
    // started again for another one.
    let account = app
        .client
        .state()
        .discord_user
        .clone()
        .filter(|_| may_run(app))
        .map(signed_in_as);
    if let Some(account) = account.clone()
        && on(prefs, OutsideWindow::IrcBridge)
    {
        if !RULES_SET.load(Ordering::Relaxed) {
            rules_changed(prefs);
        }
        let config = irc_bridge::Config::of(
            plugins::text_of(prefs, keys::IRC_PORT),
            plugins::text_of(prefs, keys::IRC_PASSWORD),
            plugins::text_of(prefs, keys::IRC_HISTORY),
        );
        subscriptions.push(Subscription::run_with((account, config), |(_, config)| {
            service(irc_bridge::serve(config.clone()))
        }));
    }
    if let Some(account) = account
        && on(prefs, OutsideWindow::FolderMirror)
    {
        subscriptions.push(Subscription::run_with(
            (account, mirror_folder(app)),
            |(_, folder)| service(folder_mirror::run(folder.clone())),
        ));
    }
    let dialog = app
        .win
        .settings
        .get()
        .and_then(|settings| settings.system_tools_extra());
    if app.window_shows()
        && matches!(
            dialog,
            Some(crate::settings::Extra::OutsideWindow(
                OutsideWindow::IrcBridge | OutsideWindow::FolderMirror
            ))
        )
    {
        subscriptions.push(
            iced::time::every(Duration::from_secs(2)).map(|_| Message::OutsideWindow(Event::Tick)),
        );
    }
    subscriptions
}

pub fn update(app: &App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => Task::none(),
        Event::OpenMirror => {
            let folder = mirror_folder(app);
            if std::fs::create_dir_all(&folder).is_ok() {
                crate::browser::open_folder(&folder);
            }
            Task::none()
        }
    }
}
