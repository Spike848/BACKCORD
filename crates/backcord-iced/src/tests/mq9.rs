//! The plugins of `settings/pages/mq9_plugins.rs` and `mq9.rs`: their
//! cards, Custom Menu's rows, Share Setup's file and Soften This Message.

use super::{interact, preview, right_click, shows};
use crate::{
    app::Message,
    mq9::Event as Mq9Event,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq9_plugins::{self, Mq9, Setting},
    },
};

const MINE: &str = "Nice, let's get a game going.";
const RILEYS: &str = "Yep. I should be free after dinner.";

/// A setting changed in Settings, which is closed again.
fn set(app: &mut crate::app::App, setting: Setting) {
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let _ = app.update(Message::Settings(Event::Pref(Pref::Mq9(setting))));
    let _ = app.update(Message::Settings(Event::Close));
}

#[test]
fn the_mq9_plugins_start_off_in_their_sections_and_are_kept() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let switches = crate::settings::plugin_switches(app.ctx());
    for plugin in Mq9::ALL {
        let card = switches
            .iter()
            .find(|switch| switch.name == plugin.name())
            .unwrap_or_else(|| panic!("{}'s card", plugin.name()));
        assert!(!card.on, "{} starts off", plugin.name());
        assert_eq!(
            PluginGroup::of(&Pref::Mq9(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq9(plugin)))));
        assert!(
            shows(&app, "Turn it on to use this."),
            "{plugin:?}'s dialog"
        );
    }
    let _ = app.update(Message::Settings(Event::Extra(None)));
    set(&mut app, Setting::On(Mq9::GiveawayJoiner, true));
    set(
        &mut app,
        Setting::Text(mq9_plugins::LLM_KEY, "sk-secret".into()),
    );
    let kept = crate::layout::Layout::read(folder.path());
    assert!(mq9_plugins::is_on(&kept.prefs, Mq9::GiveawayJoiner));
    // The model's key never goes in a shared setup.
    let shared = crate::mq9::share_value(folder.path(), false)
        .expect("the setup")
        .to_string();
    assert!(!shared.contains("sk-secret"), "{shared}");
    assert!(shared.contains("giveaway_joiner"), "the switches go");
}

#[test]
fn custom_menu_rows_write_and_send_with_the_message_put_in() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mq9::CustomMenu, true));
    set(
        &mut app,
        Setting::Text(mq9_plugins::MENU_LABELS[0], "Thank".into()),
    );
    set(
        &mut app,
        Setting::Text(mq9_plugins::MENU_ACTIONS[0], "thanks {author}".into()),
    );
    set(
        &mut app,
        Setting::Text(mq9_plugins::MENU_LABELS[1], "Cheer".into()),
    );
    set(
        &mut app,
        Setting::Text(mq9_plugins::MENU_ACTIONS[1], "send: GG {author}!".into()),
    );
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Thank").expect("the row");
    });
    assert_eq!(app.composer.draft.text(), "thanks Riley");
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Cheer").expect("the row");
    });
    assert!(
        app.client
            .state()
            .messages
            .iter()
            .any(|message| message.body == "GG Riley!"),
        "sent"
    );
    assert_eq!(
        app.client.state().draft(),
        "thanks Riley",
        "the draft stays"
    );
}

#[test]
fn soften_this_message_is_only_on_ones_own() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, MINE));
    assert!(!shows(&app, "Soften This Message"), "off");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    set(&mut app, Setting::On(Mq9::Soften, true));
    interact(&mut app, |ui| right_click(ui, MINE));
    assert!(shows(&app, "Soften This Message"));
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(!shows(&app, "Soften This Message"), "someone else's");
}

#[test]
fn a_shared_setup_goes_into_the_message_box() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    let path = crate::mq9::share_value(folder.path(), false).expect("the setup");
    assert_eq!(path["format"], "backcord-settings");
    let file = folder.path().join("setup.json");
    std::fs::write(&file, path.to_string()).expect("the file");
    let _ = app.update(Message::Mq9(Mq9Event::Shared(
        "discord:10:11".into(),
        Ok(file),
    )));
    assert_eq!(app.client.state().staged().len(), 1, "the file waits");
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Your setup is in the message box: send it.")
    );
}

#[test]
fn a_shared_setup_has_no_private_notes() {
    let folder = tempfile::tempdir().expect("a folder");
    let layout = serde_json::json!({ "notes_by_room": { "discord:1:2": "SECRET" } });
    std::fs::write(folder.path().join("layout.json"), layout.to_string()).expect("written");
    let shared = crate::mq9::share_value(folder.path(), false)
        .expect("the setup")
        .to_string();
    assert!(!shared.contains("SECRET"), "{shared}");
}
