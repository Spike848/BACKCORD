//! Soundboard Log, Voice Priority Ducking and Network Diagnostic
//! (`settings/pages/mq6_plugins.rs` and `mq6.rs`).

use backcord_core::{mq6_nat, voice};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    mq6::{self, Event as Mq6Event},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq6_plugins::{self, Mq6, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mq6(setting)));
}

fn dialog(app: &mut App, plugin: Mq6) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq6(plugin)))));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn they_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq6::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mq6_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mq6(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq6_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq6_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq6_plugins::is_on(&kept.prefs, Mq6::PriorityDucking),
        "after a restart"
    );
}

/// Soundboard Log lists a sound someone played, once for each time it
/// played, with who played it, and nothing while it's off.
#[test]
fn the_soundboard_log_lists_what_others_played() {
    let (mut app, _folder) = preview();
    mq6::clear_log();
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
    assert!(mq6::logged().is_empty(), "off: nothing is kept");
    set(&mut app, Setting::On(Mq6::SoundboardLog, true));
    let _ = app.shell_sync();
    assert!(mq6::logged().is_empty(), "what played before isn't logged");
    let later = now + std::time::Duration::from_millis(40);
    play(&mut app, "72", "Mq6 Quack", later);
    let _ = app.shell_sync();
    assert_eq!(
        mq6::logged().len(),
        1,
        "once, however often the window syncs"
    );
    play(
        &mut app,
        "72",
        "Mq6 Quack",
        later + std::time::Duration::from_millis(40),
    );
    let logged = mq6::logged();
    assert_eq!(logged.len(), 2, "played again");
    assert_eq!(logged[0].sound, "72");
    assert_eq!(logged[0].user, "4242");
    assert!(logged[0].link().ends_with("/soundboard-sounds/72"));
    dialog(&mut app, Mq6::SoundboardLog);
    assert!(shows(&app, "Copy Link") && shows(&app, "Empty the Log"));
    interact(&mut app, |ui| {
        ui.click("Empty the Log").expect("the button");
    });
    assert!(mq6::logged().is_empty());
    assert!(!shows(&app, "Copy Link"));
}

/// Voice Priority Ducking's cut and priorities are set in its dialog and
/// kept, and the call's mixer is told while it's on.
#[test]
fn priority_ducking_keeps_its_priorities_and_tells_the_mixer() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mq6::PriorityDucking, true));
    set(
        &mut app,
        Setting::Text(
            mq6_plugins::DUCK_LEVELS,
            mq6::with_level("", "4242", "Ann", 8),
        ),
    );
    dialog(&mut app, Mq6::PriorityDucking);
    assert!(shows(&app, "OTHERS WITH A PRIORITY") && shows(&app, "Ann"));
    assert!(shows(&app, "15%"));
    interact(&mut app, |ui| {
        ui.click("+5%").expect("the button");
    });
    assert_eq!(mq6::step(&app.layout.prefs), 20);
    interact(&mut app, |ui| {
        ui.click("+").expect("the button");
    });
    assert_eq!(
        stored(&folder)["mq6_text"],
        serde_json::json!({"duck_levels": "4242:9:Ann", "duck_step": "20"})
    );
    let _ = app.shell_sync();
    assert!(backcord_core::mq6_duck::on());
    set(&mut app, Setting::On(Mq6::PriorityDucking, false));
    let _ = app.shell_sync();
    assert!(!backcord_core::mq6_duck::on());
}

/// Network Diagnostic's dialog shows what the check found, with a report
/// to copy; none of it is kept.
#[test]
fn the_network_diagnostic_shows_its_report() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mq6::NetworkDiagnostic, true));
    dialog(&mut app, Mq6::NetworkDiagnostic);
    assert!(shows(&app, "Run the Check"));
    assert!(!shows(&app, "REPORT"));
    let seen = |server: &str, address: &str| mq6_nat::Seen {
        server: server.into(),
        address: address.parse().ok(),
        ms: Some(12),
    };
    let report = mq6_nat::Report {
        local: "192.168.1.5:5000".parse().ok(),
        seen: vec![
            seen("stun.one:3478", "203.0.113.7:6000"),
            seen("stun.two:3478", "203.0.113.7:6001"),
        ],
        verdict: mq6_nat::Verdict::Symmetric,
        port_kept: false,
        signalling: Ok(31),
    };
    let _ = app.update(Message::Mq6(Mq6Event::NatCame(Ok(report))));
    assert!(shows(&app, "Symmetric NAT (an address per destination)"));
    assert!(shows(&app, "Copy Report"));
    let text = |key: &str| mq6_plugins::text_of(&app.layout.prefs, key).to_owned();
    assert!(text(mq6::NAT_REPORT).contains("seen as 203.0.113.7:6001 in 12 ms"));
    assert!(text(mq6::NAT_HIDDEN).contains("seen as 203.0.x.x:6001"));
    assert!(!text(mq6::NAT_HIDDEN).contains("203.0.113.7"));
    assert!(text(mq6::NAT_REPORT).contains("reached in 31 ms"));
    assert!(stored(&folder)["mq6_text"].is_null(), "only for the moment");
    let _ = app.update(Message::Mq6(Mq6Event::NatCame(Err("It stopped.".into()))));
    assert!(shows(&app, "It stopped.") && !shows(&app, "Copy Report"));
}
