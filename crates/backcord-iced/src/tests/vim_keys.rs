//! Vim Keys, in Plugins: letters that step through the chat, while no field
//! has the keys and the plug-in is on.

use iced::keyboard::{Key, Modifiers};

use super::{change, long_history, preview, unread};
use crate::{
    app::{App, Message},
    settings::inspect_tools_page::InspectTools,
};

fn turn(app: &mut App, on: bool) {
    let key = InspectTools::VimKeys.key().to_owned();
    app.layout.prefs.mq5_on.insert(key, on);
    let _ = app.sync();
}

fn press(app: &mut App, letter: &str, modifiers: Modifiers) {
    let _ = app.update(Message::Key(Key::Character(letter.into()), modifiers));
}

fn listed() -> bool {
    let sections = crate::shortcuts::every();
    sections.iter().any(|(heading, _)| *heading == "VIM KEYS")
}

#[test]
fn the_letters_step_through_the_chat_only_while_on() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 12);
    let on = |app: &App| {
        let keyed = app.keyed.as_ref()?;
        items.iter().position(|item| item == keyed)
    };
    press(&mut app, "k", Modifiers::empty());
    assert_eq!(on(&app), None, "off until turned on");
    assert!(!listed());

    turn(&mut app, true);
    assert!(listed(), "among the shortcuts");
    let steps = [
        ("k", Modifiers::empty(), 11),
        ("k", Modifiers::empty(), 10),
        ("k", Modifiers::empty(), 9),
        ("j", Modifiers::empty(), 10),
        ("g", Modifiers::empty(), 0),
        ("k", Modifiers::empty(), 0),
        ("g", Modifiers::SHIFT, 11),
        ("j", Modifiers::empty(), 11),
    ];
    for (letter, modifiers, to) in steps {
        press(&mut app, letter, modifiers);
        assert_eq!(on(&app), Some(to), "{letter} {modifiers:?}");
    }
    press(&mut app, "g", Modifiers::empty());
    press(&mut app, "j", Modifiers::CTRL);
    assert_eq!(on(&app), Some(0), "a shortcut's letter isn't one");
    press(&mut app, "i", Modifiers::empty());
    assert_eq!(on(&app), None, "back to writing");

    turn(&mut app, false);
    press(&mut app, "k", Modifiers::empty());
    assert_eq!(on(&app), None);
    assert!(!listed());
}

#[test]
fn r_replies_e_edits_and_n_goes_to_the_next_unread() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 6);
    change(&mut app, |state| {
        for (at, message) in std::sync::Arc::make_mut(&mut state.messages)
            .iter_mut()
            .enumerate()
        {
            let message = std::sync::Arc::make_mut(message);
            message.can_reply = true;
            message.own = at == 2;
            message.can_edit = at == 2;
        }
    });
    turn(&mut app, true);
    press(&mut app, "r", Modifiers::empty());
    assert!(app.client.state().compose().is_some(), "answers the newest");
    app.client
        .dispatch(backcord_core::application::Action::CancelCompose);
    let _ = app.sync();
    press(&mut app, "i", Modifiers::empty());
    press(&mut app, "e", Modifiers::empty());
    assert!(app.composer.editing.is_some(), "edits one's own newest");
    app.client
        .dispatch(backcord_core::application::Action::CancelEdit);
    let _ = app.sync();
    // With nothing unread there's nowhere to go.
    let selected = |app: &App| app.client.state().selected.clone();
    let before = selected(&app);
    press(&mut app, "n", Modifiers::empty());
    assert_eq!(selected(&app), before, "none is unread");
    unread(&mut app, "games", 0);
    press(&mut app, "n", Modifiers::empty());
    assert_eq!(selected(&app).as_deref(), Some("games"), "the unread one");
}
