//! Translating messages: Translate in a message's menu only once a
//! service is chosen in Settings' Language, the translation under the
//! message and Revert Translation, a failure said under it, and Translate
//! before sending's preview over the composer, which Enter sends.

use backcord_core::backcord_discord::translate::{Failure, Translated};
use iced::{
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, preview, right_click, shows, text_height};
use crate::{
    app::{App, Message},
    composer::COMPOSER,
    translate::{Event, way_now},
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
        RILEYS.into(),
        way_now(&app.layout.prefs),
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

    // A refused key says so, and goes when dismissed. Another key: the
    // translation reverted would be back without asking.
    app.layout.prefs.google_translate_key = Some("another-key".into());
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    let _ = app.update(Message::Translate(Event::Translated(
        item.clone(),
        RILEYS.into(),
        way_now(&app.layout.prefs),
        Err(Failure::Key),
    )));
    let refused = "The translation service refused the API key. Check it in Settings, Language.";
    assert!(shows(&app, refused));
    let _ = app.update(Message::Translate(Event::Revert(item)));
    assert!(!shows(&app, refused));
}

/// Reverted and asked for again, a translation came from the service anew,
/// with its wait and its quota. One that failed is still asked for, and so
/// is one another language, service or account would have.
#[test]
fn a_translation_reverted_is_back_without_asking() {
    const ITALIAN: &str = "Sì. Dovrei essere libero dopo cena.";
    let (mut app, _folder) = preview();
    with_google(&mut app);
    app.layout.prefs.translate_to = Some("it".into());
    let item = rileys_item(&app);
    let toggle = |app: &mut App| {
        let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    };
    let answer = |app: &mut App, result: Result<Translated, Failure>| {
        let by = way_now(&app.layout.prefs);
        let event = Event::Translated(item.clone(), RILEYS.into(), by, result);
        let _ = app.update(Message::Translate(event));
    };
    let came = || {
        Ok(Translated {
            text: ITALIAN.into(),
            from: Some("en".into()),
        })
    };
    toggle(&mut app);
    answer(&mut app, came());
    assert!(shows(&app, ITALIAN));
    // By the menu, then by the words under the message.
    toggle(&mut app);
    assert!(!shows(&app, ITALIAN));
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(labels(&app).contains(&"Translate".to_owned()));
    app.win.menu = None;
    toggle(&mut app);
    assert!(shows(&app, ITALIAN) && !shows(&app, "Translating..."));
    let _ = app.update(Message::Translate(Event::Revert(item.clone())));
    assert!(!shows(&app, ITALIAN));
    toggle(&mut app);
    assert!(shows(&app, ITALIAN));

    // Into another language, it's asked for.
    toggle(&mut app);
    app.layout.prefs.translate_to = Some("fr".into());
    toggle(&mut app);
    assert!(shows(&app, "Translating..."));
    // One that failed isn't kept.
    answer(&mut app, Err(Failure::Busy));
    let _ = app.update(Message::Translate(Event::Revert(item.clone())));
    toggle(&mut app);
    assert!(shows(&app, "Translating..."));
    answer(&mut app, came());
    assert!(shows(&app, ITALIAN));

    // Shown, it stays as the account is left; reverted, it goes.
    app.timeline.translations.forget_reverted();
    assert!(shows(&app, ITALIAN));
    toggle(&mut app);
    app.account_left();
    toggle(&mut app);
    assert!(!shows(&app, ITALIAN), "asked for anew");
}

/// Reverted on its way, then asked of another service: the first one's late
/// answer showed as the second's, whose own was then dropped.
#[test]
fn a_late_answer_of_the_service_before_is_dropped() {
    let said = |text: &str| {
        Ok(Translated {
            text: text.into(),
            from: Some("en".into()),
        })
    };
    let (mut app, _folder) = preview();
    with_google(&mut app);
    let item = rileys_item(&app);
    let toggle = |app: &mut App| {
        let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    };
    let answer = |app: &mut App, by: u64, text: &str| {
        let event = Event::Translated(item.clone(), RILEYS.into(), by, said(text));
        let _ = app.update(Message::Translate(event));
    };
    let google = way_now(&app.layout.prefs);
    toggle(&mut app);
    toggle(&mut app);
    assert!(!shows(&app, "Translating..."), "reverted on its way");
    app.layout.prefs.translator = Some(2);
    app.layout.prefs.deepl_key = Some("a-key".into());
    let deepl = way_now(&app.layout.prefs);
    toggle(&mut app);
    answer(&mut app, google, "Il primo.");
    assert!(!shows(&app, "Il primo."));
    assert!(
        shows(&app, "Translating..."),
        "the second is still waited for"
    );
    answer(&mut app, deepl, "Il secondo.");
    assert!(shows(&app, "Il secondo."));
    // Nor was the first kept: with its service again, it's asked for.
    toggle(&mut app);
    app.layout.prefs.translator = Some(3);
    toggle(&mut app);
    assert!(shows(&app, "Translating...") && !shows(&app, "Il primo."));
}

/// A translation keeps the message's links: a long one ran out of the row.
#[test]
fn a_long_link_in_a_translation_breaks_in_its_row() {
    let (mut app, _folder) = preview();
    with_google(&mut app);
    let item = rileys_item(&app);
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    let link = format!("https://example.com/{}", "x".repeat(600));
    let _ = app.update(Message::Translate(Event::Translated(
        item,
        RILEYS.into(),
        way_now(&app.layout.prefs),
        Ok(Translated {
            text: link.clone(),
            from: Some("en".into()),
        }),
    )));
    let tall = text_height(&app, &link);
    assert!(tall > 30.0, "on more lines than one, {tall}");
}

/// Riley's message edited, as Discord tells of it: the same message with
/// another text.
fn edit_rileys(app: &mut App, item: &str, body: &str) {
    super::change(app, |state| {
        for message in std::sync::Arc::make_mut(&mut state.messages) {
            if message.item == item {
                std::sync::Arc::make_mut(message).body = body.into();
            }
        }
    });
}

#[test]
fn an_edited_messages_old_translation_goes_and_its_new_text_can_be_translated() {
    const EDITED: &str = "Sorry, I'm busy after dinner.";
    let said = |text: &str| {
        Ok(Translated {
            text: text.into(),
            from: Some("en".into()),
        })
    };
    let (mut app, _folder) = preview();
    with_google(&mut app);
    let item = rileys_item(&app);
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    let _ = app.update(Message::Translate(Event::Translated(
        item.clone(),
        RILEYS.into(),
        way_now(&app.layout.prefs),
        said("Libero dopo cena."),
    )));
    assert!(shows(&app, "Libero dopo cena."));

    edit_rileys(&mut app, &item, EDITED);
    assert!(shows(&app, EDITED));
    assert!(!shows(&app, "Libero dopo cena."), "it's of the old text");
    interact(&mut app, |ui| right_click(ui, EDITED));
    assert!(
        labels(&app).contains(&"Translate".to_owned()),
        "{:?}",
        labels(&app)
    );
    app.win.menu = None;

    // The new text is asked for; an answer for the old one, late, isn't it.
    let _asked = app.update(Message::Translate(Event::Toggle(item.clone())));
    assert!(shows(&app, "Translating..."));
    let _ = app.update(Message::Translate(Event::Translated(
        item.clone(),
        RILEYS.into(),
        way_now(&app.layout.prefs),
        said("Libero dopo cena."),
    )));
    assert!(!shows(&app, "Libero dopo cena."));
    let _ = app.update(Message::Translate(Event::Translated(
        item,
        EDITED.into(),
        way_now(&app.layout.prefs),
        said("Occupato dopo cena."),
    )));
    assert!(shows(&app, "Occupato dopo cena."));
}

#[test]
fn auto_translates_answer_for_a_text_edited_meanwhile_doesnt_show() {
    let (mut app, _folder) = preview();
    let item = rileys_item(&app);
    let answer = |body: &str| {
        Message::Translate(Event::AutoTranslated(
            item.clone(),
            body.into(),
            Ok(Translated {
                text: "Libero dopo cena.".into(),
                from: Some("it".into()),
            }),
        ))
    };
    let _ = app.update(answer("What it said before."));
    assert!(!shows(&app, "Libero dopo cena."));
    let _ = app.update(answer(RILEYS));
    assert!(shows(&app, "Libero dopo cena."), "of the text it has");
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
