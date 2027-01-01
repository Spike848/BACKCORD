//! The plug-ins for writing and messages: Quick Reply's keys, Message Click
//! Actions' double click and click to delete, Text Replace's rules in its
//! dialog, and the question about scheduled messages missed.

use backcord_core::application::{Compose, ScheduledMessage};
use iced::keyboard::{self, key};

use super::{change, interact, preview, shows};
use crate::app::Message;

/// Riley's message and one of this account's in the preview.
const RILEYS: &str = "Yep. I should be free after dinner.";
const OWN: &str = "Nice, let's get a game going.";

fn ctrl(app: &mut crate::app::App, named: key::Named, shift: bool) {
    let modifiers = if shift {
        keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT
    } else {
        keyboard::Modifiers::CTRL
    };
    let _ = app.update(Message::Key(keyboard::Key::Named(named), modifiers));
}

fn replying_to(app: &crate::app::App) -> Option<String> {
    match app.client.state().compose() {
        Some(Compose::Reply { item, .. }) => Some(item.clone()),
        _ => None,
    }
}

#[test]
fn quick_reply_steps_up_and_down_and_with_shift_edits() {
    let (mut app, _folder) = preview();
    app.layout.prefs.quick_reply = Some(true);
    crate::settings::apply_composing(&app.layout.prefs);
    let messages = app.timeline.messages.clone();
    let newest = messages
        .iter()
        .rev()
        .find(|message| message.can_reply && !message.deleted)
        .expect("a message to reply to");
    ctrl(&mut app, key::Named::ArrowUp, false);
    assert_eq!(
        replying_to(&app).as_deref(),
        Some(newest.item.as_str()),
        "Up takes the newest"
    );
    ctrl(&mut app, key::Named::ArrowUp, false);
    let above = replying_to(&app).expect("still replying");
    assert_ne!(above, newest.item, "a second Up goes above it");
    ctrl(&mut app, key::Named::ArrowDown, false);
    assert_eq!(replying_to(&app).as_deref(), Some(newest.item.as_str()));
    ctrl(&mut app, key::Named::ArrowDown, false);
    assert!(replying_to(&app).is_none(), "Down past the newest lets go");

    ctrl(&mut app, key::Named::ArrowUp, true);
    let item = app.composer.editing.clone().expect("Ctrl+Shift+Up edits");
    assert!(app.client.state().message(&item).expect("the message").own);
    ctrl(&mut app, key::Named::ArrowDown, true);
    assert!(
        app.composer.editing.is_none(),
        "Down past one's newest stops editing"
    );
}

#[test]
fn a_double_click_replies_to_others_and_edits_ones_own() {
    let (mut app, _folder) = preview();
    let double = |app: &mut crate::app::App, text: &str| {
        interact(app, |ui| {
            ui.click(text).expect("the message");
            ui.click(text).expect("the message again");
        });
    };
    // Turned off: nothing.
    app.layout.prefs.click_actions = Some(false);
    double(&mut app, RILEYS);
    assert!(replying_to(&app).is_none());

    // On, as it starts.
    app.layout.prefs.click_actions = None;
    double(&mut app, RILEYS);
    let item = replying_to(&app).expect("a double click replies");
    assert_eq!(app.client.state().message(&item).expect("it").body, RILEYS);
    let _ = app.update(Message::Write(crate::composer::Event::CancelReply));
    double(&mut app, OWN);
    let edited = app.composer.editing.clone().expect("one's own is edited");
    // A double click beside the field keeps what was written so far.
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Edit,
        crate::field::Event::Edited("a long change".into(), 13),
    )));
    super::change(&mut app, |state| {
        let messages = std::sync::Arc::make_mut(&mut state.messages);
        let mut other = messages
            .iter()
            .find(|message| message.item == edited)
            .expect("the one edited")
            .clone();
        std::sync::Arc::make_mut(&mut other).item = "another".into();
        messages.push(other);
    });
    let own: Vec<String> = app
        .timeline
        .messages
        .iter()
        .filter(|message| message.own && message.can_edit)
        .map(|message| message.item.clone())
        .collect();
    assert!(own.len() > 1, "another of one's own");
    for item in own {
        let _ = app.update(Message::Composing(crate::composing::Event::DoubleRow(
            item.as_str().into(),
        )));
        let edit = app.client.state().edit().expect("the edit");
        assert_eq!((&edit.item, edit.text.as_str()), (&edited, "a long change"));
    }
    let _ = app.update(Message::Write(crate::composer::Event::CancelEdit));

    // Its double click turned off in its settings.
    app.layout.prefs.click_double = Some(false);
    double(&mut app, RILEYS);
    assert!(replying_to(&app).is_none());
}

#[test]
fn a_click_with_backspace_held_deletes_ones_own_at_once() {
    let (mut app, _folder) = preview();
    app.layout.prefs.click_actions = Some(true);
    let own = |app: &crate::app::App| {
        app.timeline
            .messages
            .iter()
            .find(|message| message.body == OWN)
            .map(|message| message.item.clone())
    };
    let item = own(&app).expect("one's own message");
    // Someone else's isn't touched, and neither is one's own unheld.
    let _ = app.update(Message::Composing(crate::composing::Event::DeleteHeld(
        true,
    )));
    interact(&mut app, |ui| {
        ui.click(RILEYS).expect("Riley's message");
    });
    assert!(shows(&app, RILEYS));
    let _ = app.update(Message::Composing(crate::composing::Event::DeleteHeld(
        false,
    )));
    interact(&mut app, |ui| {
        ui.click(OWN).expect("the message");
    });
    assert!(own(&app).is_some());

    let _ = app.update(Message::Composing(crate::composing::Event::DeleteHeld(
        true,
    )));
    interact(&mut app, |ui| {
        ui.click(OWN).expect("the message");
    });
    assert!(
        app.client.state().confirm_delete.is_none(),
        "it isn't asked about"
    );
    let gone = app
        .client
        .state()
        .message(&item)
        .is_none_or(|message| message.deleted);
    assert!(gone, "the click deleted it");
}

#[test]
fn text_replaces_dialog_adds_a_rule_and_tries_it() {
    use crate::settings::{Extra, Pref};
    let (mut app, _folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    assert!(shows(&app, "Text Replace"), "its card");
    let _ = app.update(Message::Settings(crate::settings::Event::Extra(Some(
        Extra::TextReplace,
    ))));
    let set = |app: &mut crate::app::App, setting| {
        let _ = app.update(Message::Settings(crate::settings::Event::Pref(
            Pref::Composing(setting),
        )));
    };
    use crate::settings::ComposingSetting as Setting;
    set(&mut app, Setting::TextReplace(true));
    set(&mut app, Setting::RuleFind("(\\d+)c".into()));
    set(&mut app, Setting::RuleRegex(true));
    set(&mut app, Setting::RuleReplace("$1 °C".into()));
    set(&mut app, Setting::RuleSample("it's 20c out".into()));
    assert!(
        shows(&app, "it's 20 °C out"),
        "the rule is tried as it's written"
    );
    set(&mut app, Setting::RuleAdd);
    let rules = app.layout.prefs.text_replace_rules.clone().expect("kept");
    assert_eq!(rules.len(), 1);
    assert_eq!(
        backcord_core::text_replace::apply("20c"),
        "20 °C",
        "the core has it"
    );
    set(&mut app, Setting::TextReplace(false));
    assert_eq!(backcord_core::text_replace::apply("20c"), "20c");
}

#[test]
fn text_replaces_edit_keeps_the_rule_until_it_is_saved() {
    use crate::settings::ComposingSetting as Setting;
    use crate::settings::{Extra, Pref};
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(crate::settings::Event::Extra(Some(
        Extra::TextReplace,
    ))));
    let set = |app: &mut crate::app::App, setting| {
        let _ = app.update(Message::Settings(crate::settings::Event::Pref(
            Pref::Composing(setting),
        )));
    };
    for (find, replace) in [("a", "1"), ("b", "2")] {
        set(&mut app, Setting::RuleFind(find.into()));
        set(&mut app, Setting::RuleReplace(replace.into()));
        set(&mut app, Setting::RuleAdd);
    }
    let finds = |app: &crate::app::App| -> Vec<String> {
        let rules = app
            .layout
            .prefs
            .text_replace_rules
            .clone()
            .unwrap_or_default();
        rules.into_iter().map(|rule| rule.find).collect()
    };
    set(&mut app, Setting::RuleEdit(0));
    set(&mut app, Setting::RuleEdit(1));
    assert_eq!(finds(&app), ["a", "b"], "Edit removes nothing");
    set(&mut app, Setting::RuleFind("c".into()));
    set(&mut app, Setting::RuleAdd);
    assert_eq!(finds(&app), ["a", "c"], "Add replaces the rule edited");
}

#[test]
fn scheduled_messages_missed_while_closed_are_asked_about() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.scheduled.list = vec![ScheduledMessage {
            id: 1,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: "Good morning".into(),
            wired: None,
            silent: false,
            due_ms: 1,
            maybe_sent: true,
        }];
        state.scheduled.missed = vec![1];
        state.scheduled.asking = true;
    });
    assert!(
        !shows(&app, "Scheduled messages not sent"),
        "only while it's on"
    );
    app.layout.prefs.scheduled_messages = Some(true);
    assert!(shows(&app, "Scheduled messages not sent"));
    assert!(shows(&app, "Good morning"));
    assert!(shows(&app, "It may have been sent already."));
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(
        !shows(&app, "Scheduled messages not sent"),
        "Escape puts it off"
    );
    assert_eq!(app.client.state().scheduled.missed, [1], "unsent");
}

/// External Upload: a link that arrives after the user went to another
/// conversation doesn't go in that conversation's draft; it's copied, and
/// the notice says so. In the conversation it was sent from, it's written.
#[test]
fn an_external_upload_writes_its_link_only_where_it_was_sent_from() {
    use crate::{app::Message, file_hosts::Event};
    let (mut app, _folder) = super::preview();
    let here = app.client.state().selected.clone().expect("a room open");
    app.file_host_uploading = Some("somewhere else".into());
    let _ = app.update(Message::FileHost(Event::Done(
        "a.png".into(),
        Ok("https://files.example/a.png".into()),
    )));
    assert_eq!(app.client.state().draft(), "");
    assert!(
        app.client
            .state()
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("its link is copied")),
        "the notice says where the link went"
    );
    assert!(app.file_host_uploading.is_none());
    app.file_host_uploading = Some(here);
    let _ = app.update(Message::FileHost(Event::Done(
        "b.png".into(),
        Ok("https://files.example/b.png".into()),
    )));
    assert_eq!(app.client.state().draft(), "https://files.example/b.png ");
}

/// Anon.li Drop: its link, which has the file's key, never goes in another
/// conversation's draft than the one it was sent from.
#[test]
fn an_anonli_upload_writes_its_link_only_where_it_was_sent_from() {
    use crate::{anonli::Event, app::Message};
    let (mut app, _folder) = super::preview();
    let here = app.client.state().selected.clone().expect("a room open");
    let done = || {
        Message::AnonLi(Event::Done(
            "a.png".into(),
            Ok("https://anon.example/d/1#key".into()),
        ))
    };
    app.anonli_uploading = Some("somewhere else".into());
    let _ = app.update(done());
    assert_eq!(app.client.state().draft(), "");
    assert!(app.anonli_uploading.is_none());
    app.anonli_uploading = Some(here);
    let _ = app.update(done());
    assert_eq!(app.client.state().draft(), "https://anon.example/d/1#key ");
}

/// Upload with Anon.li Drop and External Upload: a file chosen after the
/// user went to another conversation still uploads for the one its dialog
/// was opened in, so its link isn't written in the other's draft.
#[test]
fn an_upload_is_for_the_conversation_its_file_dialog_was_opened_in() {
    let (mut app, _folder) = preview();
    app.layout.prefs.anonli = Some(true);
    app.layout.prefs.anonli_api_key = Some("ak_test".into());
    app.layout.prefs.file_hosts = Some(true);
    // The uploads themselves are tasks, which don't run here.
    let _ = app.update(Message::AnonLi(crate::anonli::Event::Chosen(
        "somewhere else".into(),
        Some("a.png".into()),
    )));
    assert_eq!(app.anonli_uploading.as_deref(), Some("somewhere else"));
    let _ = app.update(Message::FileHost(crate::file_hosts::Event::Chosen(
        "somewhere else".into(),
        Some("b.png".into()),
    )));
    assert_eq!(app.file_host_uploading.as_deref(), Some("somewhere else"));
}

/// Add Attachments: the files chosen join the edit their dialog was opened
/// from, not one of another message begun meanwhile.
#[test]
fn files_chosen_for_an_edit_dont_join_another_messages() {
    use crate::composing::Event;
    use backcord_core::{
        application::Action,
        chat::{ChatMessage, Event as Told},
    };
    use std::sync::Arc;
    const ROOM: &str = "discord:10:11";
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client.dispatch(Action::Navigate(
        backcord_core::application::Navigation::Server("discord:10".into()),
    ));
    app.client.dispatch(Action::SelectRoom(ROOM.into()));
    app.client.apply(Told::Timeline {
        room: ROOM.into(),
        messages: Vec::new(),
    });
    change(&mut app, |state| {
        state.messages = Arc::new(
            ["d:100", "d:101"]
                .map(|item| {
                    Arc::new(ChatMessage {
                        id: item.into(),
                        item: item.into(),
                        author: "Alice".into(),
                        body: "Notes".into(),
                        timestamp: 1,
                        own: true,
                        can_edit: true,
                        ..Default::default()
                    })
                })
                .into(),
        );
    });
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "notes").expect("a file");
    app.client.dispatch(Action::Edit("d:101".into()));
    let _ = app.sync();
    let added = |app: &crate::app::App| app.client.state().edit().expect("an edit").added.len();
    let chosen =
        |item: &str| Message::Composing(Event::EditAttached(item.into(), vec![notes.clone()]));
    let _ = app.update(chosen("d:100"));
    assert_eq!(added(&app), 0, "chosen for the other message");
    let _ = app.update(chosen("d:101"));
    assert_eq!(added(&app), 1);
}

/// An edit an earlier run left opens in its message's row, with what was
/// written, and closes as any other.
#[test]
fn an_edit_left_by_an_earlier_run_opens_its_field() {
    use backcord_core::{
        application::Action,
        chat::{ChatMessage, Event as Told, Unfinished, UnfinishedEdit},
    };
    use std::sync::Arc;
    const ROOM: &str = "discord:10:11";
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    app.client.dispatch(Action::Navigate(
        backcord_core::application::Navigation::Server("discord:10".into()),
    ));
    app.client.dispatch(Action::SelectRoom(ROOM.into()));
    let _ = app.sync();
    app.client.apply(Told::Unfinished {
        room: ROOM.into(),
        what: Box::new(Unfinished {
            edit: Some(UnfinishedEdit {
                item: "d:101".into(),
                text: "Notes, half wri".into(),
                own_files: 0,
                removed: Vec::new(),
                added: Vec::new(),
                silent: false,
            }),
            ..Unfinished::default()
        }),
        gone: false,
    });
    let _ = app.sync();
    assert!(app.composer.editing.is_none(), "its message isn't there");
    app.client.apply(Told::Timeline {
        room: ROOM.into(),
        messages: vec![Arc::new(ChatMessage {
            id: "d:101".into(),
            item: "d:101".into(),
            author: "Alice".into(),
            body: "Notes".into(),
            timestamp: 1,
            own: true,
            can_edit: true,
            ..Default::default()
        })],
    });
    let _ = app.sync();
    assert_eq!(app.composer.editing.as_deref(), Some("d:101"));
    assert_eq!(app.composer.edit.text(), "Notes, half wri");
    let _ = app.update(Message::Write(crate::composer::Event::CancelEdit));
    let _ = app.sync();
    assert!(app.composer.editing.is_none() && app.client.state().edit().is_none());
}
