//! What did I miss (`missed.rs`): the button on the bar over unread
//! messages, and its panel.

use std::sync::Arc;

use iced::keyboard::{Key, Modifiers, key::Named};

use super::{change, long_history, preview, shows};
use crate::{
    app::{App, Message},
    missed::Event,
};

const BUTTON: &str = "What did I miss";

/// Thirty messages, unread from `first` on, the eleventh a mention.
fn unread_from(app: &mut App, first: usize) {
    let items = long_history(app, 30);
    change(app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        for message in messages.iter_mut() {
            let message = Arc::make_mut(message);
            message.mentions_me = false;
            message.replies_to_me = false;
        }
        Arc::make_mut(&mut messages[10]).mentions_me = true;
        state.first_unread = Some(items[first].clone());
        state.caught_up = false;
    });
}

#[test]
fn its_button_shows_only_when_on_and_many_are_unread() {
    let (mut app, _folder) = preview();
    unread_from(&mut app, 2);
    assert!(!shows(&app, BUTTON), "off at first");
    let _ = app.update(Message::Missed(Event::Toggle));
    assert!(app.missed.is_none());
    app.layout.prefs.missed_panel = Some(true);
    assert!(shows(&app, BUTTON));
    unread_from(&mut app, 25);
    assert!(!shows(&app, BUTTON), "five are quick to read");
}

#[test]
fn its_panel_lists_what_stands_out_and_goes_there() {
    let (mut app, _folder) = preview();
    app.layout.prefs.missed_panel = Some(true);
    unread_from(&mut app, 2);
    let _ = app.update(Message::Missed(Event::Toggle));
    assert!(shows(&app, "Mentions of you"));
    assert!(!shows(&app, "Replies to you"), "none");
    assert!(shows(&app, "28 messages looked through"));
    let _ = app.key(Key::Named(Named::Escape), Modifiers::default());
    assert!(app.missed.is_none());
    let _ = app.update(Message::Missed(Event::Toggle));
    let _ = app.update(Message::Missed(Event::Jump("long-10".into())));
    assert!(app.missed.is_none());
    assert_eq!(
        app.client
            .state()
            .jump
            .as_ref()
            .map(|(item, _)| item.as_str()),
        Some("long-10")
    );
}
