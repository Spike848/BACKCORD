//! Soundboard Log, Voice Priority Ducking and Network Diagnostic
//! (`settings/pages/call_extras_page.rs` and `call_extras.rs`).

use backcord_core::{nat_check, voice};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    call_extras::{self, Event as CallExtrasEvent},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        call_extras_page::{self, CallExtras, Setting},
    },
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::CallExtras(setting)));
}

fn dialog(app: &mut App, plugin: CallExtras) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::CallExtras(
        plugin,
    )))));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn they_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in CallExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!call_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::CallExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(call_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq6_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        call_extras_page::is_on(&kept.prefs, CallExtras::PriorityDucking),
        "after a restart"
    );
}

/// Soundboard Log lists a sound someone played, once for each time it
/// played, with who played it, and nothing while it's off.
#[test]
fn the_soundboard_log_lists_what_others_played() {
    let (mut app, _folder) = preview();
    call_extras::clear_log();
    let sound = |id: &str, name: &str| voice::SoundChoice {
        id: id.into(),
        name: name.into(),
        emoji: String::new(),
        picture: None,
        favorite: false,
        guild: None,
        volume: 100,
        added_by: None,
    };
    let play = |app: &mut App, id: &str, name: &str, at| {
        app.client
            .app
            .state
            .voice
            .echo(sound(id, name), voice::Origin::Discord, "4242", at);
        let _ = app.shell_sync();
    };
    let now = std::time::Instant::now();
    play(&mut app, "71", "Off Horn", now);
    assert!(call_extras::logged().is_empty(), "off: nothing is kept");
    set(&mut app, Setting::On(CallExtras::SoundboardLog, true));
    let _ = app.shell_sync();
    assert!(
        call_extras::logged().is_empty(),
        "what played before isn't logged"
    );
    let later = now + std::time::Duration::from_millis(40);
    play(&mut app, "72", "Mq6 Quack", later);
    let _ = app.shell_sync();
    assert_eq!(
        call_extras::logged().len(),
        1,
        "once, however often the window syncs"
    );
    play(
        &mut app,
        "72",
        "Mq6 Quack",
        later + std::time::Duration::from_millis(40),
    );
    let logged = call_extras::logged();
    assert_eq!(logged.len(), 2, "played again");
    assert_eq!(logged[0].sound, "72");
    assert_eq!(logged[0].user, "4242");
    assert!(logged[0].link().ends_with("/soundboard-sounds/72"));
    dialog(&mut app, CallExtras::SoundboardLog);
    assert!(shows(&app, "Copy Link") && shows(&app, "Empty the Log"));
    interact(&mut app, |ui| {
        ui.click("Empty the Log").expect("the button");
    });
    assert!(call_extras::logged().is_empty());
    assert!(!shows(&app, "Copy Link"));
}

/// Voice Priority Ducking's cut and priorities are set in its dialog and
/// kept, and the call's mixer is told while it's on.
#[test]
fn priority_ducking_keeps_its_priorities_and_tells_the_mixer() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(CallExtras::PriorityDucking, true));
    set(
        &mut app,
        Setting::Text(
            call_extras_page::DUCK_LEVELS,
            call_extras::with_level("", "4242", "Ann", 8),
        ),
    );
    dialog(&mut app, CallExtras::PriorityDucking);
    assert!(shows(&app, "OTHERS WITH A PRIORITY") && shows(&app, "Ann"));
    assert!(shows(&app, "15%"));
    interact(&mut app, |ui| {
        ui.click("+5%").expect("the button");
    });
    assert_eq!(call_extras::step(&app.layout.prefs), 20);
    interact(&mut app, |ui| {
        ui.click("+").expect("the button");
    });
    assert_eq!(
        stored(&folder)["mq6_text"],
        serde_json::json!({"duck_levels": "4242:9:Ann", "duck_step": "20"})
    );
    let _ = app.shell_sync();
    assert!(backcord_core::priority_ducking::on());
    set(&mut app, Setting::On(CallExtras::PriorityDucking, false));
    let _ = app.shell_sync();
    assert!(!backcord_core::priority_ducking::on());
}

/// Network Diagnostic's dialog shows what the check found, with a report
/// to copy; none of it is kept.
#[test]
fn the_network_diagnostic_shows_its_report() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(CallExtras::NetworkDiagnostic, true));
    dialog(&mut app, CallExtras::NetworkDiagnostic);
    assert!(shows(&app, "Run the Check"));
    assert!(!shows(&app, "REPORT"));
    let seen = |server: &str, address: &str| nat_check::Seen {
        server: server.into(),
        address: address.parse().ok(),
        ms: Some(12),
    };
    let report = nat_check::Report {
        local: "192.168.1.5:5000".parse().ok(),
        seen: vec![
            seen("stun.one:3478", "203.0.113.7:6000"),
            seen("stun.two:3478", "203.0.113.7:6001"),
        ],
        verdict: nat_check::Verdict::Symmetric,
        port_kept: false,
        signalling: Ok(31),
    };
    let _ = app.update(Message::CallExtras(CallExtrasEvent::NatCame(Ok(report))));
    assert!(shows(&app, "Symmetric NAT (an address per destination)"));
    assert!(shows(&app, "Copy Report"));
    let text = |key: &str| call_extras_page::text_of(&app.layout.prefs, key).to_owned();
    assert!(text(call_extras::NAT_REPORT).contains("seen as 203.0.113.7:6001 in 12 ms"));
    assert!(text(call_extras::NAT_HIDDEN).contains("seen as 203.0.x.x:6001"));
    assert!(!text(call_extras::NAT_HIDDEN).contains("203.0.113.7"));
    assert!(text(call_extras::NAT_REPORT).contains("reached in 31 ms"));
    assert!(stored(&folder)["mq6_text"].is_null(), "only for the moment");
    let _ = app.update(Message::CallExtras(CallExtrasEvent::NatCame(Err(
        "It stopped.".into(),
    ))));
    assert!(shows(&app, "It stopped.") && !shows(&app, "Copy Report"));
}
