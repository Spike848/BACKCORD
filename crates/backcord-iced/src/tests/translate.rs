//! Translating messages: Translate in a message's menu only once a
//! service is chosen in Settings' Language, the translation under the
//! message and Revert Translation, a failure said under it, and Translate
//! before sending's preview over the composer, which Enter sends.

use backcord_core::backcord_discord::translate::{Failure, Translated};
use iced::{
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, preview, right_click, shows};
use crate::{
    app::{App, Message},
    composer::COMPOSER,
    translate::Event,
};

/// Riley's message in the preview.
const RILEYS: &str = "Yep. I should be free after dinner.";

/// The open menu's labels.
fn labels(app: &App) -> Vec<String> {
    app.win
        .menu
        .as_ref()
        .map(|menu| menu.rows.iter().map(|row| row.label.to_string()).collect())
        .unwrap_or_default()
}

fn rileys_item(app: &App) -> String {
    app.client
        .state()
        .messages
        .iter()
        .find(|message| message.body == RILEYS)
        .expect("Riley's message")
        .item
        .clone()
}

/// Google Translate chosen, with a key.
fn with_google(app: &mut App) {
    app.layout.prefs.translator = Some(3);
    app.layout.prefs.google_translate_key = Some("a-key".into());
}

#[test]
fn translate_waits_for_a_service_then_shows_the_translation_under_the_message() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(
        !labels(&app).contains(&"Translate".to_owned()),
        "nothing to translate with: {:?}",
        labels(&app)
    );
    app.win.menu = None;

    with_google(&mut app);
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(
        labels(&app).contains(&"Translate".to_owned()),
        "{:?}",
        labels(&app)
    );
    app.win.menu = None;

    // Asked: it says so under the message until the service answers.
    let item = rileys_item(&app);
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    assert!(shows(&app, "Translating..."));
    let _ = app.update(Message::Translate(Event::Translated(
        item.clone(),
        Ok(Translated {
            text: "Sì. Dovrei essere libero dopo cena.".into(),
            from: Some("en".into()),
        }),
    )));
    assert!(shows(&app, RILEYS), "the original stays");
    assert!(shows(&app, "Sì. Dovrei essere libero dopo cena."));
    assert!(shows(&app, "Translated from English"));

    // The menu offers going back, which takes it away.
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(
        labels(&app).contains(&"Revert Translation".to_owned()),
        "{:?}",
        labels(&app)
    );
    app.win.menu = None;
    let _ = app.update(Message::Translate(Event::Toggle(item.clone())));
    assert!(!shows(&app, "Sì. Dovrei essere libero dopo cena."));

    // A refused key says so, and goes when dismissed.
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    let _ = app.update(Message::Translate(Event::Translated(
        item.clone(),
        Err(Failure::Key),
    )));
    let refused = "The translation service refused the API key. Check it in Settings, Language.";
    assert!(shows(&app, refused));
    let _ = app.update(Message::Translate(Event::Revert(item)));
    assert!(!shows(&app, refused));
}

#[test]
fn translate_before_sending_previews_the_translation_and_enter_sends_it() {
    let (mut app, _folder) = preview();
    with_google(&mut app);
    app.layout.prefs.translate_sent = true;
    app.layout.prefs.translate_sent_to = Some("it".into());
    let before = app.client.state().messages.len();
    let room = app.client.state().selected.clone().expect("a room");
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("see you later");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert_eq!(
        app.client.state().messages.len(),
        before,
        "nothing sent yet"
    );
    assert!(shows(&app, "Translating..."));
    assert_eq!(app.composer.draft.text(), "see you later");

    let _ = app.update(Message::Translate(Event::Draft(
        room.clone(),
        "see you later".into(),
        Ok(Translated {
            text: "a dopo".into(),
            from: Some("en".into()),
        }),
    )));
    assert!(shows(&app, "a dopo"));
    assert!(shows(
        &app,
        "Translated into Italiano. Enter sends the translation."
    ));
    assert!(shows(&app, "Send original"));

    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let messages = &app.client.state().messages;
    assert_eq!(messages.len(), before + 1);
    assert_eq!(messages.last().expect("sent").body, "a dopo");
    assert!(app.composer.translation.is_none());

    // Send original sends what was written, after a failure too.
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("bye");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let _ = app.update(Message::Translate(Event::Draft(
        room,
        "bye".into(),
        Err(Failure::Unreachable),
    )));
    assert!(shows(&app, "Couldn't reach the translation service."));
    let _ = app.update(Message::Translate(Event::SendOriginal));
    let messages = &app.client.state().messages;
    assert_eq!(messages.len(), before + 2);
    assert_eq!(messages.last().expect("sent").body, "bye");
}

#[test]
fn settings_offer_a_service_and_say_what_is_sent() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Language,
    )));
    assert!(shows(&app, "TRANSLATE MESSAGES"));
    assert!(!shows(&app, "API KEY"), "no service chosen");
    assert!(!shows(&app, "Translate before sending"));
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(
        crate::settings::Pref::Translation(crate::settings::Translation::Service(2)),
    )));
    assert_eq!(app.layout.prefs.translator, Some(2));
    assert!(shows(&app, "API KEY"));
    assert!(shows(&app, "Write your API key to translate."));
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(
        crate::settings::Pref::Translation(crate::settings::Translation::Key("abc:fx".into())),
    )));
    assert_eq!(app.layout.prefs.deepl_key.as_deref(), Some("abc:fx"));
    assert!(!shows(&app, "abc:fx"), "the key shows masked");
    assert!(shows(&app, "TRANSLATE INTO"));
    assert!(shows(&app, "Translate before sending"));
    assert!(crate::translate::service(&app.layout.prefs).is_some());
}
