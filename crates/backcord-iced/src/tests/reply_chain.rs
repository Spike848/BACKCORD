//! Reply Chain, in Plugins: the chain a message is in, beside the chat.

use std::sync::Arc;

use backcord_core::chat::Reply;
use iced::{
    Point,
    keyboard::{Key, Modifiers, key::Named},
};

use super::{change, long_history, preview, shows};
use crate::{
    app::{App, Message},
    inspect_tools::Event as Tools,
    menus::MenuAct,
    reply_chain::{Event, beside},
    settings::inspect_tools_page::InspectTools,
};

const LOST: &str = "The message before this one couldn't be loaded.";

fn turn(app: &mut App, on: bool) {
    let key = InspectTools::ReplyChain.key().to_owned();
    app.layout.prefs.mq5_on.insert(key, on);
    let _ = app.sync();
}

/// Messages 1, 3 and 4 answer each other; the one 1 answers isn't loaded.
fn chained() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    app.shell.frame = iced::Size::new(1600.0, 900.0);
    crate::window_bar::fit_window(&mut app);
    long_history(&mut app, 6);
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        for (at, to) in [(1, "lost"), (3, "long-1"), (4, "long-3")] {
            Arc::make_mut(&mut messages[at]).reply = Some(Reply {
                author: "Sam".into(),
                avatar: None,
                body: "Before".into(),
                emoji: Vec::new(),
                item: Some(to.into()),
                color: None,
                tag: None,
            });
        }
    });
    (app, folder)
}

fn has_row(app: &mut App, index: usize) -> bool {
    let _ = crate::menus::open_menu(app, index, Point::new(400.0, 300.0));
    let menu = app.win.menu.take().expect("a menu");
    menu.rows
        .iter()
        .any(|row| matches!(row.act, MenuAct::ReplyChain))
}

fn open(app: &mut App, item: &str) {
    let _ = app.update(Message::InspectTools(Tools::Chain(Event::Open(
        item.into(),
    ))));
}

#[test]
fn a_messages_chain_shows_beside_the_chat_in_order() {
    let (mut app, _folder) = chained();
    assert!(!has_row(&mut app, 3), "off until turned on");
    open(&mut app, "long-3");
    assert!(!beside(&app));
    turn(&mut app, true);
    assert!(has_row(&mut app, 3) && has_row(&mut app, 1));
    assert!(
        !has_row(&mut app, 0),
        "it answers none, and none answers it"
    );

    open(&mut app, "long-3");
    let chain = app.client.state().reply_chain.as_ref().expect("a chain");
    let items: Vec<&str> = chain.messages().map(|one| one.item.as_str()).collect();
    assert_eq!(items, ["long-1", "long-3", "long-4"]);
    assert!(shows(&app, "Reply Chain") && shows(&app, LOST));
    assert!(!crate::header::members_shown(&app));
    assert_eq!(
        crate::conversation::side_width(&app),
        crate::thread::aside_width(&app)
    );
    // A message in it is found in the chat, and it stays.
    let _ = app.update(Message::InspectTools(Tools::Chain(Event::Jump(
        "long-1".into(),
    ))));
    assert!(beside(&app));
}

#[test]
fn it_goes_by_escape_with_its_room_and_with_the_plug_in() {
    let (mut app, _folder) = chained();
    turn(&mut app, true);
    open(&mut app, "long-3");
    assert!(beside(&app));
    let _ = app.update(Message::Key(Key::Named(Named::Escape), Modifiers::empty()));
    assert!(!beside(&app), "Escape");

    open(&mut app, "long-3");
    turn(&mut app, false);
    assert!(!beside(&app), "turned off");

    turn(&mut app, true);
    open(&mut app, "long-3");
    assert!(beside(&app));
    app.client
        .dispatch(backcord_core::application::Action::Open("games".into()));
    let _ = app.sync();
    assert!(!beside(&app) && !shows(&app, LOST), "another conversation");
}
