//! Emoji Packs and Twitch Emotes: their cards among the plug-ins, and their
//! settings, kept in layout.json.

use super::{interact, preview, shows};
use crate::{
    app::Message,
    emojiplus,
    settings::{Event, Extra, Section, look_plugins::Look},
};

#[test]
fn emoji_packs_and_twitch_emotes_have_cards_and_settings_that_are_kept() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let switches = crate::settings::plugin_switches(app.ctx());
    for name in ["Emoji Packs", "Twitch Emotes"] {
        let card = switches
            .iter()
            .find(|switch| switch.name == name)
            .unwrap_or_else(|| panic!("{name}'s card"));
        assert!(!card.on, "{name} starts off");
    }

    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Look(
        Look::EmojiPacks,
    )))));
    for shown in [
        "EMOJI SET",
        "Twemoji",
        "Noto Color Emoji",
        "Fluent Emoji 3D",
        "OpenMoji",
        "System",
        "Custom font file",
        "Choose Font File…",
    ] {
        assert!(shows(&app, shown), "{shown}");
    }
    interact(&mut app, |ui| {
        ui.click("OpenMoji").expect("the set");
    });
    let kept = |app: &crate::app::App, key: &str| app.layout.prefs.look_text.get(key).cloned();
    assert_eq!(kept(&app, emojiplus::PACK).as_deref(), Some("openmoji"));
    // Off, the set chosen draws nothing: Twemoji stays.
    assert_eq!(emojiplus::chosen(&app.layout.prefs), None);
    let stored: serde_json::Value = serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON");
    assert_eq!(stored["look_text"][emojiplus::PACK], "openmoji");

    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Look(
        Look::TwitchEmotes,
    )))));
    for shown in [
        "EXTRA TWITCH CHANNELS",
        "Load Channels",
        "Reload Emotes",
        "Only whole words",
        "Match upper and lower case exactly",
    ] {
        assert!(shows(&app, shown), "{shown}");
    }
    // Both choices are on until turned off.
    assert_eq!(kept(&app, emojiplus::LOOSE), None);
    interact(&mut app, |ui| {
        ui.click("Only whole words").expect("the switch");
    });
    assert_eq!(kept(&app, emojiplus::LOOSE).as_deref(), Some("1"));
    interact(&mut app, |ui| {
        ui.click("Only whole words").expect("the switch");
    });
    assert_eq!(kept(&app, emojiplus::LOOSE), None);
}
