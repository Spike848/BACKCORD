//! Show Changes, Compare and Changed Words, and Jump to Date by a day written
//! in words.

use std::sync::Arc;

use backcord_core::chat::ChatMessage;

use super::{change, long_history, preview, shows};
use crate::{
    app::{App, Message},
    menus::MenuAct,
    message_changes::{self, Act, Event, Shown},
    word_diff::Change,
};

/// Changes the message at `index` of the open conversation.
fn with_message(app: &mut App, index: usize, with: impl FnOnce(&mut ChatMessage)) {
    change(app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        with(Arc::make_mut(&mut messages[index]));
    });
}

fn acts(app: &App, item: &str) -> Vec<MenuAct> {
    let said = app.client.state().message(item).expect("a message");
    message_changes::message_rows(app, said)
        .into_iter()
        .map(|row| row.act)
        .collect()
}

fn turn(app: &mut App, plugin: &str, on: bool) {
    app.layout.prefs.mq5_on.insert(plugin.into(), on);
}

fn words(event: Event) -> Message {
    Message::InspectTools(crate::inspect_tools::Event::Words(event))
}

#[test]
fn show_changes_marks_each_edit_the_newest_first() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 5);
    assert!(acts(&app, &items[2]).is_empty(), "never edited");
    with_message(&mut app, 2, |said| {
        said.history = vec!["see you at five".into(), "see you at six".into()];
        said.body = "see you at six, ok".into();
    });
    assert_eq!(acts(&app, &items[2]), [MenuAct::MessageWords(Act::Changes)]);
    let _ = message_changes::act(&mut app, Act::Changes, &items[2]);
    let Some(Shown::Changes { steps, .. }) = &app.inspect_tools.words.shown else {
        panic!("the dialog");
    };
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].before, "see you at six");
    assert_eq!(
        *steps[1].pieces,
        [
            (Change::Same, "see you at ".to_owned()),
            (Change::Gone, "five".to_owned()),
            (Change::Come, "six".to_owned()),
        ]
    );
    assert!(shows(&app, "Changes"));
    assert!(shows(&app, "Edit 2 of 2"));
    assert!(shows(&app, "Edit 1 of 2"));
    let _ = app.update(words(Event::Close));
    assert!(app.inspect_tools.words.shown.is_none());
}

/// A channel's name is escaped in a message's text, where it's now: an
/// earlier text has it elsewhere, and so does one with a spoiler covered.
#[test]
fn a_channels_name_reads_the_same_in_every_version() {
    use backcord_core::mention::{Mentioned, Target};
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 5);
    app.layout.prefs.spoilers = 0;
    let name = r"#dev\_chat";
    with_message(&mut app, 2, |said| {
        said.history = vec![format!("come to {name}")];
        said.body = format!("||a secret|| come over to {name}");
        said.mentions = vec![Mentioned {
            text: name.into(),
            target: Target::Channel("discord:10:11".into()),
            color: None,
            at: said.body.find(name).into_iter().collect(),
        }];
        said.spoilers = true;
    });
    let _ = message_changes::act(&mut app, Act::Changes, &items[2]);
    let Some(Shown::Changes { steps, .. }) = &app.inspect_tools.words.shown else {
        panic!("the dialog");
    };
    assert_eq!(steps[0].before, "come to #dev_chat");
    let after: String = steps[0]
        .pieces
        .iter()
        .filter(|(change, _)| *change != Change::Gone)
        .map(|(_, words)| words.as_str())
        .collect();
    assert_eq!(after, "(spoiler) come over to #dev_chat");
}

/// What the chat covers, the dialog doesn't tell.
#[test]
fn covered_words_stay_covered() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 5);
    app.layout.prefs.spoilers = 0;
    with_message(&mut app, 1, |said| {
        said.history = vec!["it was ||the butler||".into()];
        said.body = "it was ||the cook||, wasn't it".into();
        said.spoilers = true;
    });
    let _ = message_changes::act(&mut app, Act::Changes, &items[1]);
    let told = format!("{:?}", app.inspect_tools.words.shown);
    assert!(told.contains("wasn"), "{told}");
    assert!(!told.contains("butler") && !told.contains("cook"), "{told}");
    app.inspect_tools.words.shown = None;
    with_message(&mut app, 1, |said| said.blocked = true);
    assert!(acts(&app, &items[1]).is_empty(), "a blocked person's");
    let _ = message_changes::act(&mut app, Act::Changes, &items[1]);
    assert!(app.inspect_tools.words.shown.is_none());
}

#[test]
fn two_messages_compare_the_older_first() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 5);
    assert!(acts(&app, &items[1]).is_empty(), "off");
    turn(&mut app, "message_compare", true);
    assert_eq!(acts(&app, &items[3]), [MenuAct::MessageWords(Act::Pick)]);
    let _ = message_changes::act(&mut app, Act::Pick, &items[3]);
    assert_eq!(
        acts(&app, &items[3]),
        [MenuAct::MessageWords(Act::Pick)],
        "not with itself"
    );
    assert_eq!(
        acts(&app, &items[1]),
        [
            MenuAct::MessageWords(Act::With),
            MenuAct::MessageWords(Act::Pick)
        ]
    );
    let _ = message_changes::act(&mut app, Act::With, &items[1]);
    let sides = |app: &App| match &app.inspect_tools.words.shown {
        Some(Shown::Compared { first, second, .. }) => (first.item.clone(), second.item.clone()),
        _ => panic!("the dialog"),
    };
    assert_eq!(sides(&app), (items[1].clone(), items[3].clone()));
    assert!(shows(&app, "Message Compare"));
    let _ = app.update(words(Event::Swap));
    assert_eq!(sides(&app), (items[3].clone(), items[1].clone()));
    let _ = app.update(words(Event::Close));
    assert!(app.inspect_tools.words.picked.is_some(), "still picked");
    turn(&mut app, "message_compare", false);
    crate::inspect_tools::sync(&mut app);
    assert!(app.inspect_tools.words.picked.is_none(), "off, it goes");
}

#[test]
fn of_two_messages_of_a_second_the_lower_id_is_older() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 5);
    for (index, item) in [(1, "discord:100"), (2, "discord:99")] {
        with_message(&mut app, index, |said| {
            said.item = item.into();
            said.timestamp = 1000;
        });
    }
    let messages = app.client.state().messages.clone();
    for picked in [[1, 2], [2, 1]] {
        let picked = picked.map(|index| messages[index].clone());
        message_changes::compare(&mut app, &picked);
        let Some(Shown::Compared { first, .. }) = &app.inspect_tools.words.shown else {
            panic!("the dialog");
        };
        assert_eq!(first.item, "discord:99");
    }
}

#[test]
fn compare_is_for_two_messages_with_a_text() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 5);
    with_message(&mut app, 4, |said| said.body.clear());
    let messages = app.client.state().messages.clone();
    assert!(message_changes::comparable(&app, &messages[0..2]));
    assert!(!message_changes::comparable(&app, &messages[0..3]));
    assert!(!message_changes::comparable(&app, &messages[3..5]));
    message_changes::compare(&mut app, &messages[0..2]);
    assert!(shows(&app, "Message Compare"));
}

/// Changed Words draws the earlier versions with what changed; off, they
/// read as they did.
#[test]
fn changed_words_is_off_until_turned_on() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 5);
    with_message(&mut app, 4, |said| {
        said.history = vec!["an earlier version".into()];
    });
    assert!(!message_changes::marks(&app.layout.prefs));
    assert!(shows(&app, "an earlier version"));
    turn(&mut app, "changed_words", true);
    assert!(message_changes::marks(&app.layout.prefs));
    assert!(shows(&app, "Message number 4"), "the row still draws");
}

/// A day written after Jump to Date is Enter's; in an ordinary search it's
/// a row under Search for, and Enter searches.
#[test]
fn a_day_written_in_the_search_box_is_jumped_to() {
    use crate::search::Event as Search;
    use crate::search_popout::{self, PopoutEvent};
    use backcord_core::chat::Command;
    let (mut app, _folder) = super::header::in_general();
    let type_in = |app: &mut App, text: &str| {
        app.searching.caret = text.len();
        let _ = app.update(Message::Search(Search::Text(text.into())));
    };
    let asked = |app: &App| {
        app.client
            .sent
            .iter()
            .any(|command| matches!(command, Command::Around { .. }))
    };
    app.searching.focused = true;
    app.client.sent.clear();
    type_in(&mut app, "yesterday");
    assert_eq!(app.searching.lit, None, "Enter searches");
    let _ = app.update(Message::Search(Search::Popout(PopoutEvent::Pick(1))));
    assert!(asked(&app), "its row goes there");
    assert!(app.searching.text.is_empty() && app.searching.hidden);

    app.client.sent.clear();
    app.searching.focused = true;
    app.searching.hidden = false;
    app.searching.jumping = true;
    type_in(&mut app, "3 weeks");
    assert_eq!(app.searching.lit, None, "no day yet");
    type_in(&mut app, "3 weeks ago");
    assert_eq!(app.searching.lit, Some(0));
    let _ = search_popout::choose(&mut app);
    assert!(asked(&app));
    assert!(!app.searching.dating && !app.searching.jumping);
}

/// A picture of a message, and its page, leave its spoilers covered as the
/// chat does.
#[test]
fn a_message_drawn_to_send_keeps_its_spoilers_covered() {
    let (mut app, _folder) = super::preview();
    let said = backcord_core::chat::ChatMessage {
        item: "s0".into(),
        body: "the killer is ||Bob||".into(),
        ..Default::default()
    };
    let words = crate::message_page::words(app.ctx(), &said);
    assert!(words.starts_with("the killer is "), "{words}");
    assert!(!words.contains("Bob"), "{words}");
    app.layout.prefs.spoilers = 2;
    let words = crate::message_page::words(app.ctx(), &said);
    assert_eq!(words, "the killer is Bob");
}
