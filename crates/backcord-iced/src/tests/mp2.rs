//! The "mp2" plug-ins: their cards and settings among the plug-ins, their
//! rows in a message's menu, and what Skip Confirmations and Confirm First
//! do to what the window asks of the core.

use backcord_core::application::Action;

use super::{interact, preview, right_click, shows};
use crate::{
    app::Message,
    mp2_actions, mp2_text,
    settings::{
        Event, Extra, Pref, Section,
        mp2_plugins::{self, Mp2, Setting},
    },
};

const MINE: &str = "Nice, let's get a game going.";
const RILEYS: &str = "Yep. I should be free after dinner.";

/// A setting changed in Settings, which is closed again.
fn set(app: &mut crate::app::App, setting: Setting) {
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let _ = app.update(Message::Settings(Event::Pref(Pref::Mp2(setting))));
    let _ = app.update(Message::Settings(Event::Close));
}

fn turn_on(app: &mut crate::app::App, plugin: Mp2) {
    set(app, Setting::On(plugin, true));
}

fn write(app: &mut crate::app::App, key: &str, text: &str) {
    set(app, Setting::Text(key.to_owned(), text.to_owned()));
}

fn item_of(app: &crate::app::App, text: &str) -> String {
    app.client
        .state()
        .messages
        .iter()
        .find(|message| message.body == text)
        .map(|message| message.item.clone())
        .expect("the message")
}

#[test]
fn the_mp2_plugins_have_cards_off_until_turned_on_and_their_settings_are_kept() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let switches = crate::settings::plugin_switches(app.ctx());
    for plugin in Mp2::ALL {
        let card = switches
            .iter()
            .find(|switch| switch.name == plugin.name())
            .unwrap_or_else(|| panic!("{}'s card", plugin.name()));
        assert_eq!(
            card.on,
            plugin == Mp2::AnsiColours,
            "{} starts off",
            plugin.name()
        );
    }
    // ANSI Colours alone is on until turned off.
    assert_eq!(
        *mp2_text::config(),
        mp2_text::Config {
            ansi: true,
            ..mp2_text::Config::default()
        }
    );

    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mp2(
        Mp2::HighlightWords,
    )))));
    assert!(shows(&app, "WORDS") && shows(&app, "COLOUR"));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mp2(
        Mp2::ScriptBadge,
    )))));
    assert!(shows(&app, "ALPHABETS YOU READ") && shows(&app, "Cyrillic"));
    interact(&mut app, |ui| {
        ui.click("Cyrillic").expect("the switch");
    });
    assert_eq!(
        mp2_plugins::text(&app.layout.prefs, mp2_plugins::SCRIPTS_READ),
        "Latin,Cyrillic"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mp2(
        Mp2::SkipConfirmations,
    )))));
    assert!(shows(&app, "Delete a message") && shows(&app, "Block someone"));
    let _ = app.update(Message::Settings(Event::Extra(None)));

    turn_on(&mut app, Mp2::HighlightWords);
    write(&mut app, mp2_plugins::WORDS, "Game, dinner");
    write(&mut app, mp2_plugins::WORD_COLOUR, "#00ff00");
    turn_on(&mut app, Mp2::ScriptBadge);
    let config = mp2_text::config();
    assert_eq!(config.words, ["game", "dinner"]);
    assert_eq!(config.word_colour, 0x00ff00);
    assert_eq!(
        config.read,
        [mp2_text::Script::Latin, mp2_text::Script::Cyrillic]
    );
    assert!(config.scripts && config.ansi && !config.skip_delete);

    crate::layout::flush(folder.path());
    let stored: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
    )
    .expect("JSON");
    assert_eq!(stored["mp2_on"]["highlight_words"], true);
    assert_eq!(stored["mp2_text"]["highlight_words"], "Game, dinner");
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mp2_plugins::is_on(&kept.prefs, Mp2::ScriptBadge),
        "after a restart"
    );

    // The words chosen are coloured in the messages laid out again.
    let coloured = app.timeline.looks.iter().any(|look| {
        look.body
            .body
            .parts
            .iter()
            .flat_map(|part| &part.runs)
            .any(|run| run.color == Some(0x00ff00) && run.text.eq_ignore_ascii_case("game"))
    });
    assert!(coloured, "the timeline's rows follow");
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn quote_writes_the_message_in_the_composer_in_the_format_chosen() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(!shows(&app, "Quote") && !shows(&app, "Edit Locally"), "off");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));

    turn_on(&mut app, Mp2::CustomQuote);
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Quote").expect("Quote");
    });
    assert!(app.win.menu.is_none());
    let draft = app.composer.draft.text();
    assert!(draft.starts_with(&format!("> {RILEYS}\n<@")), "{draft:?}");

    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, String::new(), 0);
    write(&mut app, mp2_plugins::QUOTE_FORMAT, "{author}: {text}");
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Quote").expect("Quote");
    });
    assert_eq!(app.composer.draft.text(), format!("Riley: {RILEYS}"));
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn a_message_edited_locally_shows_its_new_text_only_here() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Mp2::LocalEdit);
    let item = item_of(&app, RILEYS);
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Edit Locally").expect("Edit Locally");
    });
    assert!(mp2_actions::open(&app.mp2));
    assert!(shows(&app, "As Sent") && shows(&app, "Save"));
    // What's typed goes in the dialog's text, then Save keeps it.
    let _ = app.update(Message::Mp2(mp2_actions::Event::Local(
        iced::widget::text_editor::Action::SelectAll,
    )));
    let _ = app.update(Message::Mp2(mp2_actions::Event::Local(
        iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
            std::sync::Arc::new("I never said that.".to_owned()),
        )),
    )));
    interact(&mut app, |ui| {
        ui.click("Save").expect("Save");
    });
    assert!(!mp2_actions::open(&app.mp2));
    assert!(shows(&app, "I never said that.") && shows(&app, "Edited only for you"));
    assert!(!shows(&app, RILEYS));
    assert_eq!(
        app.client
            .state()
            .message(&item)
            .map(|message| message.body.as_str()),
        Some(RILEYS),
        "the message itself is as it was"
    );
    // As Sent puts Discord's text back.
    interact(&mut app, |ui| right_click(ui, "I never said that."));
    interact(&mut app, |ui| {
        ui.click("Edit Locally").expect("Edit Locally");
    });
    interact(&mut app, |ui| {
        ui.click("As Sent").expect("As Sent");
    });
    assert!(shows(&app, RILEYS) && !shows(&app, "Edited only for you"));
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn skip_confirmations_deletes_without_the_question() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Mp2::SkipConfirmations);
    interact(&mut app, |ui| right_click(ui, MINE));
    interact(&mut app, |ui| {
        ui.click("Delete message").expect("Delete message");
    });
    assert!(app.client.state().confirm_delete.is_none(), "it didn't ask");
    assert!(!shows(&app, MINE), "the message went");
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn skip_confirmations_still_asks_what_its_setting_leaves() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Mp2::SkipConfirmations);
    write(&mut app, mp2_plugins::KEEP_DELETE, "1");
    interact(&mut app, |ui| right_click(ui, MINE));
    interact(&mut app, |ui| {
        ui.click("Delete message").expect("Delete message");
    });
    assert!(app.client.state().confirm_delete.is_some(), "it asked");
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn confirm_first_holds_a_reaction_on_an_old_message_until_yes() {
    let (mut app, _folder) = preview();
    let item = item_of(&app, RILEYS);
    let mine = |app: &crate::app::App| {
        app.client.state().message(&item).is_some_and(|message| {
            message
                .reactions
                .iter()
                .any(|reaction| reaction.key == "🦀")
        })
    };
    // The message has a time, as Discord's do.
    super::change(&mut app, |state| {
        let messages = std::sync::Arc::make_mut(&mut state.messages);
        for message in messages.iter_mut().filter(|message| message.item == item) {
            std::sync::Arc::make_mut(message).timestamp = 1_000;
        }
    });
    turn_on(&mut app, Mp2::ConfirmFirst);
    // Every message counts as old.
    write(&mut app, mp2_plugins::REACTION_DAYS, "0");
    let react = || Action::React {
        item: item.clone(),
        key: "🦀".into(),
    };
    app.client.dispatch(react());
    assert!(!mine(&app), "held");
    assert!(mp2_actions::open(&app.mp2));
    assert!(shows(
        &app,
        "This message is old. Add your reaction to it all the same?"
    ));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(!mine(&app) && !mp2_actions::open(&app.mp2));

    app.client.dispatch(react());
    interact(&mut app, |ui| {
        ui.click("Yes").expect("Yes");
    });
    assert!(mine(&app), "added once answered");
    assert!(!mp2_actions::open(&app.mp2));
    // Taking it back asks nothing.
    app.client.dispatch(react());
    assert!(!mp2_actions::open(&app.mp2));

    // A call started from a DM's header is held too.
    if let Some(room) = app
        .client
        .state()
        .rooms
        .iter()
        .find(|room| room.direct && room.people.is_empty())
        .map(|room| room.id.clone())
    {
        app.client.dispatch(Action::StartVideoCall(room));
        assert!(mp2_actions::open(&app.mp2));
        assert!(shows(&app, "Start a call here? It rings this chat."));
        let _ = app.update(Message::Mp2(mp2_actions::Event::Close));
        assert!(!mp2_actions::open(&app.mp2));
    }

    // A new message's reaction isn't held.
    write(&mut app, mp2_plugins::REACTION_DAYS, "100000");
    app.client.dispatch(Action::React {
        item: item.clone(),
        key: "🐙".into(),
    });
    assert!(!mp2_actions::open(&app.mp2));
    mp2_text::set(mp2_text::Config::default());
}

#[test]
fn the_editors_text_comes_back_to_the_composer_of_its_chat() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Mp2::ExternalEditor);
    let room = app.client.state().selected.clone().expect("a room");
    let _ = app.update(Message::Mp2(mp2_actions::Event::Edited(
        room.clone(),
        String::new(),
        Ok("written outside\nin two lines".into()),
    )));
    assert_eq!(app.composer.draft.text(), "written outside\nin two lines");
    // Typed on meanwhile: neither is lost.
    let _ = app.update(Message::Mp2(mp2_actions::Event::Edited(
        room.clone(),
        "as it was given".into(),
        Ok("more".into()),
    )));
    assert_eq!(
        app.composer.draft.text(),
        "written outside\nin two lines\nmore"
    );
    let _ = app.update(Message::Mp2(mp2_actions::Event::Edited(
        room,
        "written outside\nin two lines\nmore".into(),
        Ok("written outside\nin two lines".into()),
    )));
    // Another chat's draft is left alone.
    let _ = app.update(Message::Mp2(mp2_actions::Event::Edited(
        "elsewhere".into(),
        String::new(),
        Ok("lost".into()),
    )));
    assert_eq!(app.composer.draft.text(), "written outside\nin two lines");
    mp2_text::set(mp2_text::Config::default());
}
