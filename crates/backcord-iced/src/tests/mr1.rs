//! The call tools of `settings/pages/mr1_plugins.rs` and `mr1.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    mr1::{Event as Mr1Event, VstFlip},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mr1_plugins::{self, Mr1, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mr1(setting)));
}

/// Each is a card of Plugins in Voice, off as it starts, and its switch is
/// kept; each card's gear opens its dialog.
#[test]
fn the_call_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mr1::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mr1_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mr1(Setting::On(plugin, true))),
            Some(PluginGroup::Voice)
        );
        // Voice Relay stays off: it would change this process's calls.
        if plugin != Mr1::VoiceRelay {
            set(&mut app, Setting::On(plugin, true));
            assert!(mr1_plugins::is_on(&app.layout.prefs, plugin));
            assert_eq!(stored(&folder)["mr1_on"][plugin.key()], true);
        }
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr1(plugin)))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mr1_plugins::is_on(&kept.prefs, Mr1::QuietCall),
        "after a restart"
    );
    set(&mut app, Setting::On(Mr1::QuietCall, false));
    set(&mut app, Setting::On(Mr1::MicVst, false));
}

/// Microphone VST Plugins lists what's added, keeps it, says why a file
/// that isn't a plugin didn't load, and moves and removes them.
#[test]
fn microphone_vst_plugins_lists_moves_and_removes() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(Mr1::MicVst, true));
    for path in ["/nowhere/first.dll", "/nowhere/second.dll"] {
        set(&mut app, Setting::Text(mr1_plugins::VST_PATH, path.into()));
        let _ = app.update(Message::Mr1(Mr1Event::VstAdd));
    }
    let listed = |app: &App| {
        crate::mr1::vst_list(mr1_plugins::text_of(
            &app.layout.prefs,
            mr1_plugins::VST_LIST,
        ))
        .into_iter()
        .map(|item| item.path)
        .collect::<Vec<_>>()
    };
    assert_eq!(listed(&app), ["/nowhere/first.dll", "/nowhere/second.dll"]);
    assert!(
        mr1_plugins::text_of(&app.layout.prefs, mr1_plugins::VST_PATH).is_empty(),
        "the field empties"
    );
    assert!(
        stored(&folder)["mr1_text"]["vst_list"]
            .as_str()
            .is_some_and(|kept| kept.contains("second.dll"))
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr1(
        Mr1::MicVst,
    )))));
    assert!(shows(&app, "first.dll"));
    let said = crate::mr1::vst_said();
    let why = said
        .iter()
        .find(|(path, _)| path == "/nowhere/first.dll")
        .and_then(|(_, word)| word.as_ref().err())
        .expect("a missing file doesn't load");
    assert!(shows(&app, &format!("Not loaded: {why}")), "it says why");
    let _ = app.update(Message::Mr1(Mr1Event::VstFlip(1, VstFlip::Up)));
    assert_eq!(listed(&app), ["/nowhere/second.dll", "/nowhere/first.dll"]);
    let _ = app.update(Message::Mr1(Mr1Event::VstFlip(0, VstFlip::On)));
    assert!(
        !crate::mr1::vst_list(mr1_plugins::text_of(
            &app.layout.prefs,
            mr1_plugins::VST_LIST
        ))[0]
            .on
    );
    let _ = app.update(Message::Mr1(Mr1Event::VstFlip(0, VstFlip::Remove)));
    assert_eq!(listed(&app), ["/nowhere/first.dll"]);
    set(&mut app, Setting::On(Mr1::MicVst, false));
    assert!(backcord_core::mr1_vst::loaded().is_empty());
}

/// Double Call offers nothing until a second saved account is chosen, and
/// a voice channel handed to an account window waits in its file.
#[test]
fn double_call_needs_a_second_account() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mr1::DoubleCall, true));
    assert!(!crate::mr1::offers_double(&app), "no second account");
    set(
        &mut app,
        Setting::Text(mr1_plugins::DOUBLE_ACCOUNT, "42".into()),
    );
    assert!(
        !crate::mr1::offers_double(&app),
        "nor a saved one, in the preview"
    );
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr1(
        Mr1::DoubleCall,
    )))));
    assert!(shows(&app, "Join muted, to listen"));
}
