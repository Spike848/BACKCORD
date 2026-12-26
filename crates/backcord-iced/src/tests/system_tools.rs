//! The system tools of `settings/pages/system_tools_page.rs` and `system_tools.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    desktop::Heard,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        system_tools_page::{self, Setting, SystemTools},
    },
    system_tools::Event as SystemToolsEvent,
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
    let _ = app.settings_apply(Event::Pref(Pref::SystemTools(setting)));
}

/// Each is a card of Plugins in Tools, off as it starts, and its switch is
/// kept; each card's gear opens its dialog.
#[test]
fn the_system_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in SystemTools::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            system_tools_page::is_on(&app.layout.prefs, plugin),
            plugin == SystemTools::Integrity
        );
        assert_eq!(
            PluginGroup::of(&Pref::SystemTools(Setting::On(plugin, true))),
            Some(PluginGroup::Tools)
        );
        if plugin != SystemTools::VlessTunnel {
            set(&mut app, Setting::On(plugin, true));
            assert!(system_tools_page::is_on(&app.layout.prefs, plugin));
            assert_eq!(stored(&folder)["mq11_on"][plugin.key()], true);
        }
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::SystemTools(
            plugin,
        )))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        system_tools_page::is_on(&kept.prefs, SystemTools::Authenticator),
        "after a restart"
    );
}

/// Authenticator adds a key from its fields, keeps it but not what was
/// typed, shows its code, and removes it.
#[test]
fn the_authenticator_adds_shows_and_removes_keys() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(SystemTools::Authenticator, true));
    set(
        &mut app,
        Setting::Text(system_tools_page::TOTP_NAME, "Mail".into()),
    );
    set(
        &mut app,
        Setting::Text(system_tools_page::TOTP_SECRET, "nope!".into()),
    );
    let _ = app.update(Message::SystemTools(SystemToolsEvent::TotpAdd));
    assert!(
        !system_tools_page::text_of(&app.layout.prefs, crate::system_tools::TOTP_SAID).is_empty()
    );
    set(
        &mut app,
        Setting::Text(
            system_tools_page::TOTP_SECRET,
            "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ".into(),
        ),
    );
    let _ = app.update(Message::SystemTools(SystemToolsEvent::TotpAdd));
    let kept = stored(&folder)["mq11_text"].clone();
    assert_eq!(
        kept["totp_keys"],
        "Mail|GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ|SHA1|6|30"
    );
    assert!(
        kept.get("~totp_secret").is_none(),
        "what's typed isn't kept"
    );
    assert_eq!(
        system_tools_page::text_of(&app.layout.prefs, system_tools_page::TOTP_SECRET),
        ""
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::SystemTools(
        SystemTools::Authenticator,
    )))));
    assert!(shows(&app, "Mail"));
    assert!(
        crate::system_tools::subscriptions(&app).len() == 1,
        "the codes' clock runs while the dialog is open"
    );
    let _ = app.update(Message::SystemTools(SystemToolsEvent::TotpRemove(0)));
    assert_eq!(stored(&folder)["mq11_text"]["totp_keys"], "");
}

/// A command from a later start runs a keybind's action only while
/// Command-Line Actions is on, and doesn't bring the window up as a link.
#[test]
fn a_later_start_runs_a_command_only_while_its_switch_is_on() {
    use crate::layout::InputMode;
    let (mut app, _folder) = preview();
    let command = || Heard::Launched {
        token: None,
        link: Some("backcord:action/toggle_voice_mode".into()),
    };
    let before = app.layout.voice.input_mode;
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(command())));
    assert_eq!(app.layout.voice.input_mode, before, "off: ignored");
    assert!(app.shell.pending_link.is_none(), "not a place to open");
    set(&mut app, Setting::On(SystemTools::CliActions, true));
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(command())));
    assert_ne!(app.layout.voice.input_mode, before, "on: run");
    let after = app.layout.voice.input_mode;
    assert!(matches!(
        after,
        InputMode::PushToTalk | InputMode::VoiceActivity
    ));
    assert_eq!(
        crate::system_tools::action_named("toggle-mute"),
        Some(backcord_core::keybinds::Action::ToggleMute)
    );
    assert_eq!(
        crate::system_tools::action_named("push_to_talk"),
        None,
        "held ones aren't run"
    );
    assert_eq!(crate::system_tools::action_named("nothing"), None);
}

/// Startup Integrity Check keeps a checked copy while on, which a broken
/// settings file is read back from, and deletes it when turned off.
#[test]
fn the_integrity_check_puts_a_broken_settings_file_back() {
    let (mut app, folder) = preview();
    let copied =
        |message: &Message| matches!(message, Message::SystemTools(SystemToolsEvent::Copied(_)));
    set(&mut app, Setting::On(SystemTools::Integrity, true));
    // Made off the window's thread, which says so meanwhile.
    let copying = app.update(Message::SystemTools(SystemToolsEvent::IntegrityBackup));
    let said = |app: &App| {
        system_tools_page::text_of(&app.layout.prefs, crate::system_tools::INTEGRITY_SAID)
            .to_owned()
    };
    assert_eq!(said(&app), "Making a copy…");
    super::bring(&mut app, copying, copied);
    assert!(said(&app).starts_with("Copy made at"), "{}", said(&app));
    assert!(folder.path().join("layout.json.copy").exists());
    std::fs::write(folder.path().join("layout.json"), b"{broken").unwrap();
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        system_tools_page::is_on(&kept.prefs, SystemTools::Integrity),
        "read from the copy"
    );
    // Turned off while one is made: it goes, and nothing says it's there.
    let copying = app.update(Message::SystemTools(SystemToolsEvent::IntegrityBackup));
    set(&mut app, Setting::On(SystemTools::Integrity, false));
    super::bring(&mut app, copying, copied);
    crate::system_tools::finish_copy();
    assert!(!folder.path().join("layout.json.copy").exists());
    assert_eq!(said(&app), "");
}

/// Memory Ceiling checks only with a ceiling, and says the peak.
#[test]
fn the_memory_ceiling_checks_and_says_the_peak() {
    let (mut app, _folder) = preview();
    assert_eq!(crate::system_tools::ceiling_mb(&app.layout.prefs), None);
    set(
        &mut app,
        Setting::Text(system_tools_page::MEMORY_MB, "1".into()),
    );
    assert_eq!(
        crate::system_tools::ceiling_mb(&app.layout.prefs),
        None,
        "off"
    );
    set(&mut app, Setting::On(SystemTools::MemoryCeiling, true));
    assert_eq!(crate::system_tools::ceiling_mb(&app.layout.prefs), Some(1));
    let _ = app.update(Message::SystemTools(SystemToolsEvent::MemoryCheck));
    assert!(
        system_tools_page::text_of(&app.layout.prefs, crate::system_tools::MEMORY_SAID)
            .contains("went past")
    );
}
