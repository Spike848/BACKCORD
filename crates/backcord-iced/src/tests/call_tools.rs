//! The call tools of `settings/pages/call_tools_page.rs` and `call_tools.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    call_tools::{Event as CallToolsEvent, VstFlip},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        call_tools_page::{self, CallTools, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::CallTools(setting)));
}

/// Each is a card of Plugins in Voice, off as it starts, and its switch is
/// kept; each card's gear opens its dialog.
#[test]
fn the_call_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in CallTools::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!call_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::CallTools(Setting::On(plugin, true))),
            Some(PluginGroup::Voice)
        );
        // Voice Relay stays off: it would change this process's calls.
        if plugin != CallTools::VoiceRelay {
            set(&mut app, Setting::On(plugin, true));
            assert!(call_tools_page::is_on(&app.layout.prefs, plugin));
            assert_eq!(stored(&folder)["mr1_on"][plugin.key()], true);
        }
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::CallTools(
            plugin,
        )))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        call_tools_page::is_on(&kept.prefs, CallTools::QuietCall),
        "after a restart"
    );
    set(&mut app, Setting::On(CallTools::QuietCall, false));
    set(&mut app, Setting::On(CallTools::MicVst, false));
}

/// Microphone VST Plugins lists what's added, keeps it, says why a file
/// that isn't a plugin didn't load, and moves and removes them.
#[test]
fn microphone_vst_plugins_lists_moves_and_removes() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(CallTools::MicVst, true));
    for path in ["/nowhere/first.dll", "/nowhere/second.dll"] {
        set(
            &mut app,
            Setting::Text(call_tools_page::VST_PATH, path.into()),
        );
        let _ = app.update(Message::CallTools(CallToolsEvent::VstAdd));
    }
    let listed = |app: &App| {
        crate::call_tools::vst_list(call_tools_page::text_of(
            &app.layout.prefs,
            call_tools_page::VST_LIST,
        ))
        .into_iter()
        .map(|item| item.path)
        .collect::<Vec<_>>()
    };
    assert_eq!(listed(&app), ["/nowhere/first.dll", "/nowhere/second.dll"]);
    assert!(
        call_tools_page::text_of(&app.layout.prefs, call_tools_page::VST_PATH).is_empty(),
        "the field empties"
    );
    assert!(
        stored(&folder)["mr1_text"]["vst_list"]
            .as_str()
            .is_some_and(|kept| kept.contains("second.dll"))
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::CallTools(
        CallTools::MicVst,
    )))));
    assert!(shows(&app, "first.dll"));
    let said = crate::call_tools::vst_said();
    let why = said
        .iter()
        .find(|(path, _)| path == "/nowhere/first.dll")
        .and_then(|(_, word)| word.as_ref().err())
        .expect("a missing file doesn't load");
    assert!(shows(&app, &format!("Not loaded: {why}")), "it says why");
    let _ = app.update(Message::CallTools(CallToolsEvent::VstFlip(1, VstFlip::Up)));
    assert_eq!(listed(&app), ["/nowhere/second.dll", "/nowhere/first.dll"]);
    let _ = app.update(Message::CallTools(CallToolsEvent::VstFlip(0, VstFlip::On)));
    assert!(
        !crate::call_tools::vst_list(call_tools_page::text_of(
            &app.layout.prefs,
            call_tools_page::VST_LIST
        ))[0]
            .on
    );
    let _ = app.update(Message::CallTools(CallToolsEvent::VstFlip(
        0,
        VstFlip::Remove,
    )));
    assert_eq!(listed(&app), ["/nowhere/first.dll"]);
    set(&mut app, Setting::On(CallTools::MicVst, false));
    assert!(backcord_core::microphone_vst::loaded().is_empty());
}

/// Double Call offers nothing until a second saved account is chosen, and
/// a voice channel handed to an account window waits in its file.
#[test]
fn double_call_needs_a_second_account() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(CallTools::DoubleCall, true));
    assert!(!crate::call_tools::offers_double(&app), "no second account");
    set(
        &mut app,
        Setting::Text(call_tools_page::DOUBLE_ACCOUNT, "42".into()),
    );
    assert!(
        !crate::call_tools::offers_double(&app),
        "nor a saved one, in the preview"
    );
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::CallTools(
        CallTools::DoubleCall,
    )))));
    assert!(shows(&app, "Join muted, to listen"));
}
