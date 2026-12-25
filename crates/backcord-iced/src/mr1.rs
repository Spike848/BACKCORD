//! What the call tools of `settings/pages/mr1_plugins.rs` do: Double Call
//! hands a voice channel to the second account's window, and that window
//! joins it; Microphone VST Plugins keeps the chain of `mr1_vst.rs` as
//! listed; Quiet Call watches the window during calls (`mr1_quiet.rs`);
//! Voice Relay sets `mr1_relay.rs` as Settings say.

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use backcord_core::{
    application::Action as CoreAction,
    backcord_discord::mr1_relay,
    mr1_quiet::{self, Meter},
    mr1_vst::{self, Listed},
    voice,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::ctx::Cx;
use crate::layout::Prefs;
use crate::settings::mr1_plugins::{self as plugins, Mr1};

/// The file Double Call hands a voice channel over in, in the second
/// account's data folder; how long it's good for.
const JOIN_FILE: &str = "mr1-join.json";
const JOIN_FOR: Duration = Duration::from_secs(120);
/// The plug-ins' settings, in the data folder.
const VST_FOLDER: &str = "vst-plugins";

#[derive(Clone, Debug)]
pub enum Event {
    /// Microphone VST Plugins: the path typed added, a file picked, or a
    /// listed one changed.
    VstAdd,
    VstBrowse,
    VstPicked(Option<String>),
    VstFlip(usize, VstFlip),
    /// Quiet Call's check, and whether the window is minimized.
    QuietTick,
    QuietMinimized(Option<bool>),
    /// An account window looks for a voice channel handed over.
    JoinCheck,
}

/// What a listed plug-in's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VstFlip {
    On,
    Bypass,
    Up,
    Down,
    Editor,
    Remove,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// A voice channel handed over to this account window: its room,
    /// whether to join muted, and when it came.
    join: Option<(String, bool, Instant)>,
    /// What was handed over last, when its file couldn't be taken away: read
    /// again, it isn't joined again.
    join_taken: Option<String>,
}

/// How each plug-in listed loaded, last time it was, and Quiet Call's measurements: shown in
/// Settings, which reads no window state.
static VST_SAID: Mutex<Vec<(String, Result<String, String>)>> = Mutex::new(Vec::new());
static QUIET: Mutex<Meter> = Mutex::new(Meter::new());

fn on(prefs: &Prefs, plugin: Mr1) -> bool {
    plugins::is_on(prefs, plugin)
}

fn say(prefs: &mut Prefs, key: &str, words: String) {
    prefs.mr1_text.insert(key.to_owned(), words);
}

/// How each listed plug-in loaded.
pub fn vst_said() -> Vec<(String, Result<String, String>)> {
    VST_SAID
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Quiet Call's measurements.
pub fn quiet_meter() -> Meter {
    *QUIET
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The plug-ins listed, one a line: whether it's on and skipped, as two
/// digits, then its file.
pub fn vst_list(written: &str) -> Vec<Listed> {
    written
        .lines()
        .filter_map(|line| {
            let (flags, path) = line.split_once(' ')?;
            let flags = flags.as_bytes();
            let path = path.trim();
            (flags.len() == 2 && !path.is_empty()).then(|| Listed {
                path: path.to_owned(),
                on: flags[0] == b'1',
                bypass: flags[1] == b'1',
            })
        })
        .collect()
}

/// `listed` as kept.
pub fn vst_kept(listed: &[Listed]) -> String {
    listed
        .iter()
        .map(|item| {
            format!(
                "{}{} {}",
                u8::from(item.on),
                u8::from(item.bypass),
                item.path
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Sets Voice Relay as Settings say, or turns it off.
pub fn apply_relay(prefs: &Prefs) {
    let (mode, server) = relay(prefs);
    mr1_relay::set(mode, server);
}

/// Voice Relay's mode and server, as Settings say.
fn relay(prefs: &Prefs) -> (mr1_relay::Mode, Option<String>) {
    if !on(prefs, Mr1::VoiceRelay) || crate::chatwin::is_child() {
        return (mr1_relay::Mode::Off, None);
    }
    let mode = if plugins::text_of(prefs, plugins::RELAY_MODE) == "only" {
        mr1_relay::Mode::Only
    } else {
        mr1_relay::Mode::Fallback
    };
    let server = plugins::text_of(prefs, plugins::RELAY_SERVER).to_owned();
    (mode, Some(server))
}

/// What Voice Relay is set to as the window opens; none to leave it. An
/// account's own window (`account_window`) with its relay off keeps the one
/// `tunnel::begin` took from the BACKCORD that opened it: turned off here,
/// its calls went straight to Discord, Relay only or not.
fn relay_at_start(
    prefs: &Prefs,
    account_window: bool,
) -> Option<(mr1_relay::Mode, Option<String>)> {
    (!account_window || on(prefs, Mr1::VoiceRelay)).then(|| relay(prefs))
}

/// Loads the plug-ins listed and on into the microphone's chain, or
/// empties it when Microphone VST Plugins is off.
pub fn apply_vst(root: &Path, prefs: &Prefs) {
    let listed = if on(prefs, Mr1::MicVst) && !crate::chatwin::is_child() {
        mr1_vst::set_folder(root.join(VST_FOLDER));
        vst_list(plugins::text_of(prefs, plugins::VST_LIST))
    } else {
        Vec::new()
    };
    let said = mr1_vst::set_chain(&listed);
    // Each file's latest word stays, so a list turned off and on again, or
    // another window's settings, can't hide why a file didn't load.
    let mut kept = VST_SAID
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for (path, word) in said {
        match kept.iter_mut().find(|(kept, _)| *kept == path) {
            Some(entry) => entry.1 = word,
            None => kept.push((path, word)),
        }
    }
}

/// As the window opens: Voice Relay and the plug-ins as Settings say.
pub fn start(root: &Path, prefs: &Prefs) {
    if crate::chatwin::is_child() {
        return;
    }
    if let Some((mode, server)) = relay_at_start(prefs, is_account_window()) {
        mr1_relay::set(mode, server);
    }
    if on(prefs, Mr1::MicVst) {
        apply_vst(root, prefs);
    }
}

/// A switch turned.
pub fn switched(cx: &Cx<'_>, plugin: Mr1) {
    match plugin {
        Mr1::VoiceRelay => apply_relay(&cx.layout.prefs),
        Mr1::MicVst => apply_vst(cx.client.root(), &cx.layout.prefs),
        Mr1::QuietCall => {
            if !on(&cx.layout.prefs, Mr1::QuietCall) {
                quiet_note(false, false);
            }
        }
        Mr1::DoubleCall => {}
    }
}

/// Quiet Call's check while a call goes on, or while it's quiet; an
/// account window's look for a voice channel handed over.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let mut subscriptions = Vec::new();
    if crate::chatwin::is_child() {
        return subscriptions;
    }
    if on(&app.layout.prefs, Mr1::QuietCall)
        && (app.client.state().voice.active() || quiet_meter().quiet())
    {
        subscriptions.push(
            iced::time::every(Duration::from_secs(3)).map(|_| Message::Mr1(Event::QuietTick)),
        );
    }
    if is_account_window() {
        subscriptions.push(join_checks(
            app.mr1.join.is_some(),
            app.client.root().join(JOIN_FILE),
        ));
    }
    subscriptions
}

/// Double Call's look for a voice channel handed over in `file`, off the
/// window's thread: the window hears of it only once one is there, or while
/// it's `joining` one.
pub(crate) fn join_checks(joining: bool, file: std::path::PathBuf) -> Subscription<Message> {
    let looks = iced::time::every(Duration::from_secs(2));
    if joining {
        return looks.map(|_| Message::Mr1(Event::JoinCheck));
    }
    looks
        .with(file)
        .filter_map(|(file, _)| file.exists().then_some(Message::Mr1(Event::JoinCheck)))
}

/// Whether this BACKCORD is an account's window of its own.
pub(crate) fn is_account_window() -> bool {
    static WINDOW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WINDOW.get_or_init(|| {
        std::env::var_os(backcord_core::backcord_discord::token::WINDOW_ACCOUNT).is_some()
    })
}

/// Notes a reading for Quiet Call, quieting the window's thread or giving
/// it back as it changes.
fn quiet_note(in_call: bool, hidden: bool) {
    let cpu = mr1_quiet::cpu_time().unwrap_or_default();
    let change = QUIET
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .note(in_call, hidden, Instant::now(), cpu);
    if let Some(quiet) = change {
        tracing::info!(quiet, "Quiet Call");
        mr1_quiet::quiet_this_thread(quiet);
        if quiet {
            backcord_core::memory::trim();
        }
    }
}

/// The window shows again: Quiet Call gives its thread back at once,
/// rather than at its next check.
pub fn window_back(app: &App) {
    if quiet_meter().quiet() {
        quiet_note(app.client.state().voice.active(), false);
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::VstAdd => {
            let path = plugins::text_of(&app.layout.prefs, plugins::VST_PATH)
                .trim()
                .trim_matches('"')
                .to_owned();
            say(&mut app.layout.prefs, plugins::VST_PATH, String::new());
            add_vst(app, path)
        }
        Event::VstBrowse => Task::perform(
            async {
                let file = rfd::AsyncFileDialog::new()
                    .set_title(tr("Choose a VST plugin"))
                    .add_filter("VST 2", &["dll", "so"])
                    .pick_file()
                    .await?;
                Some(file.path().to_string_lossy().into_owned())
            },
            |picked| Message::Mr1(Event::VstPicked(picked)),
        ),
        Event::VstPicked(None) => Task::none(),
        Event::VstPicked(Some(path)) => add_vst(app, path),
        Event::VstFlip(index, flip) => flip_vst(app, index, flip),
        Event::QuietTick => {
            if !on(&app.layout.prefs, Mr1::QuietCall) {
                return Task::none();
            }
            match app.shell.window {
                // In the tray: hidden.
                None => {
                    quiet_note(app.client.state().voice.active(), !app.others_show());
                    Task::none()
                }
                Some(id) => iced::window::is_minimized(id)
                    .map(|minimized| Message::Mr1(Event::QuietMinimized(minimized))),
            }
        }
        Event::QuietMinimized(minimized) => {
            if on(&app.layout.prefs, Mr1::QuietCall) {
                quiet_note(
                    app.client.state().voice.active(),
                    minimized.unwrap_or(false) && !app.others_show(),
                );
            }
            Task::none()
        }
        Event::JoinCheck => join_check(app),
    }
}

fn add_vst(app: &mut App, path: String) -> Task<Message> {
    if path.is_empty() || !on(&app.layout.prefs, Mr1::MicVst) {
        return app.sync();
    }
    let mut listed = vst_list(plugins::text_of(&app.layout.prefs, plugins::VST_LIST));
    if !listed.iter().any(|item| item.path == path) {
        listed.push(Listed {
            path,
            on: true,
            bypass: false,
        });
    }
    keep_vst(app, &listed);
    app.sync()
}

fn keep_vst(app: &mut App, listed: &[Listed]) {
    say(&mut app.layout.prefs, plugins::VST_LIST, vst_kept(listed));
    plugins::keep_text(app.client.root(), &app.layout.prefs);
    apply_vst(app.client.root(), &app.layout.prefs);
}

fn flip_vst(app: &mut App, index: usize, flip: VstFlip) -> Task<Message> {
    if !on(&app.layout.prefs, Mr1::MicVst) {
        return Task::none();
    }
    let mut listed = vst_list(plugins::text_of(&app.layout.prefs, plugins::VST_LIST));
    if index >= listed.len() {
        return Task::none();
    }
    match flip {
        VstFlip::On => listed[index].on = !listed[index].on,
        VstFlip::Bypass => listed[index].bypass = !listed[index].bypass,
        VstFlip::Up if index > 0 => listed.swap(index, index - 1),
        VstFlip::Down if index + 1 < listed.len() => listed.swap(index, index + 1),
        VstFlip::Up | VstFlip::Down => return Task::none(),
        VstFlip::Remove => {
            listed.remove(index);
        }
        VstFlip::Editor => {
            if let Err(error) = mr1_vst::open_editor(&listed[index].path) {
                app.client.dispatch(CoreAction::Notice(t(format!(
                    "The plugin's editor didn't open: {error}"
                ))));
            }
            return app.sync();
        }
    }
    keep_vst(app, &listed);
    app.sync()
}

/// Whether a voice channel's menu offers Join with Second Account.
pub fn offers_double(app: &App) -> bool {
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let second = plugins::text_of(prefs, plugins::DOUBLE_ACCOUNT);
    on(prefs, Mr1::DoubleCall)
        && !crate::chatwin::is_child()
        && !state.preview
        && !second.is_empty()
        && state.discord_user.as_deref() != Some(second)
        && state.saved_accounts.iter().any(|saved| saved.id == second)
}

/// What Double Call hands the second account's window.
fn join_request(room: &str, muted: bool, at_ms: u64) -> String {
    serde_json::json!({"room": room, "muted": muted, "at": at_ms}).to_string()
}

/// A request `join_request` made, if it's still good at `now_ms`.
fn read_join(written: &str, now_ms: u64) -> Option<(String, bool)> {
    let request: serde_json::Value = serde_json::from_str(written).ok()?;
    let at = request["at"].as_u64()?;
    let room = request["room"].as_str()?;
    (now_ms.saturating_sub(at) <= JOIN_FOR.as_millis() as u64
        && backcord_core::discord::parse_room(room).is_some())
    .then(|| (room.to_owned(), request["muted"].as_bool().unwrap_or(true)))
}

/// Join with Second Account: hands `room` to the second account's window,
/// opening it if it isn't open.
pub fn double_join(app: &mut App, room: String) -> Task<Message> {
    if !offers_double(app) {
        return Task::none();
    }
    let prefs = &app.layout.prefs;
    let id = plugins::text_of(prefs, plugins::DOUBLE_ACCOUNT).to_owned();
    let muted = plugins::text_of(prefs, plugins::DOUBLE_MUTED) != "off";
    let root = app.client.root().to_owned();
    let folder = crate::status::account_folder(&root, &id);
    let written = std::fs::create_dir_all(&folder).and_then(|()| {
        std::fs::write(
            folder.join(JOIN_FILE),
            join_request(&room, muted, backcord_core::clock::now_ms()),
        )
    });
    let name = app
        .client
        .state()
        .saved_accounts
        .iter()
        .find(|saved| saved.id == id)
        .map_or_else(String::new, |saved| saved.name.clone());
    let notice = match written.and_then(|()| crate::status::open_window(&root, &id)) {
        Ok(()) => t(format!("{name} joins in its own window…")),
        Err(error) => t(format!("Couldn't open {name}'s window: {error}")),
    };
    app.client.dispatch(CoreAction::Notice(notice));
    app.sync()
}

/// An account window: takes a voice channel handed over, and joins it once
/// Discord is online here and knows the channel.
fn join_check(app: &mut App) -> Task<Message> {
    let now = Instant::now();
    if app.mr1.join.is_none() {
        let file = app.client.root().join(JOIN_FILE);
        let Ok(written) = std::fs::read_to_string(&file) else {
            return Task::none();
        };
        if app.mr1.join_taken.as_deref() == Some(written.as_str()) {
            return Task::none();
        }
        if let Err(error) = std::fs::remove_file(&file) {
            tracing::debug!(%error, "Double Call: couldn't remove the handed voice channel's file");
            app.mr1.join_taken = Some(written.clone());
        }
        match read_join(&written, backcord_core::clock::now_ms()) {
            Some((room, muted)) => app.mr1.join = Some((room, muted, now)),
            None => return Task::none(),
        }
    }
    let Some((room, muted, came)) = app.mr1.join.clone() else {
        return Task::none();
    };
    let state = app.client.state();
    if state.voice.active() && state.voice.room.as_deref() == Some(room.as_str()) {
        app.mr1.join = None;
        return Task::none();
    }
    if !state.discord_online || !state.can_join_voice(&room) {
        if now.duration_since(came) > JOIN_FOR {
            app.mr1.join = None;
            app.client.dispatch(CoreAction::Notice(
                tr("Double Call: this account can't join that voice channel.").to_owned(),
            ));
            return app.sync();
        }
        return Task::none();
    }
    app.mr1.join = None;
    tracing::info!("Double Call: joining the voice channel handed over");
    if muted && !state.voice.muted {
        app.client
            .dispatch(CoreAction::Voice(voice::Command::Mute(true)));
    }
    app.client.dispatch(CoreAction::RequestJoinVoice(room));
    app.sync()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_plugin_list_as_written() {
        let listed = vec![
            Listed {
                path: "C:\\VST\\Reverb Plus.dll".into(),
                on: true,
                bypass: false,
            },
            Listed {
                path: "/vst/eq.so".into(),
                on: false,
                bypass: true,
            },
        ];
        let kept = vst_kept(&listed);
        assert_eq!(kept, "10 C:\\VST\\Reverb Plus.dll\n01 /vst/eq.so");
        assert_eq!(vst_list(&kept), listed);
        assert!(vst_list("garbage\n1 \n").is_empty());
    }

    /// An account's own window turned off, as it opened, the relay of the
    /// BACKCORD that opened it.
    #[test]
    fn an_accounts_window_keeps_the_relay_it_was_opened_with() {
        use mr1_relay::Mode;
        let mut prefs = Prefs::default();
        assert_eq!(relay_at_start(&prefs, true), None, "left as it came");
        assert_eq!(relay_at_start(&prefs, false), Some((Mode::Off, None)));
        // Its own, once on, goes first.
        prefs.mr1_on.insert(Mr1::VoiceRelay.key().to_owned(), true);
        prefs
            .mr1_text
            .insert(plugins::RELAY_MODE.to_owned(), "only".to_owned());
        prefs.mr1_text.insert(
            plugins::RELAY_SERVER.to_owned(),
            "127.0.0.1:1080".to_owned(),
        );
        let own = Some((Mode::Only, Some("127.0.0.1:1080".to_owned())));
        assert_eq!(relay_at_start(&prefs, true), own);
        assert_eq!(relay_at_start(&prefs, false), own);
    }

    #[test]
    fn a_handed_voice_channel_is_good_for_two_minutes() {
        let room = "discord:1:2";
        let written = join_request(room, false, 1_000_000);
        assert_eq!(
            read_join(&written, 1_000_000 + 60_000),
            Some((room.to_owned(), false))
        );
        assert_eq!(read_join(&written, 1_000_000 + 200_000), None, "stale");
        assert_eq!(read_join("{}", 0), None);
        assert_eq!(read_join(&join_request("nowhere", true, 5), 5), None);
    }
}
