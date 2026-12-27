//! Media Wall on one person (`person_wall.rs`): its row in their menu, their
//! links, and what stays out of it.

use std::sync::Arc;

use backcord_core::{
    application::{MediaWall, WallKind, WallPerson},
    chat::{ChatMessage, WallItem, WallLink},
};
use iced::Point;

use super::{change, header::in_general, shows};
use crate::{
    app::{App, Message},
    media_wall::Event,
};

const GENERAL: &str = "discord:10:11";
const LOUNGE: &str = "discord:10:14";
/// The middle of October 2026, whatever the time zone.
const OCTOBER: u64 = 1_792_000_000;

fn link(room: &str, title: &str, spoiler: bool) -> WallItem {
    WallItem {
        room: room.into(),
        message: Arc::new(ChatMessage {
            item: format!("d:{title}"),
            sender: "discord:4".into(),
            author: "Dave".into(),
            timestamp: OCTOBER,
            ..Default::default()
        }),
        index: 0,
        thumb: None,
        view: None,
        link: Some(WallLink {
            url: "https://site.example/page".into(),
            title: title.into(),
            spoiler,
        }),
        above: None,
    }
}

/// Dave's links in the server open.
fn open(app: &mut App) {
    change(app, |state| {
        let mut wall = MediaWall::default();
        wall.room = GENERAL.into();
        wall.person = Some(WallPerson {
            id: "4".into(),
            name: "Dave".into(),
        });
        wall.kind = WallKind::Links;
        wall.items = vec![
            link(GENERAL, "A good page", false),
            link(GENERAL, "The ending", true),
            link(LOUNGE, "From the Lounge", false),
        ];
        wall.rooms = vec![(GENERAL.into(), None), (LOUNGE.into(), None)];
        wall.pages = 1;
        wall.total = 3;
        state.media_wall = Some(wall);
    });
}

#[test]
fn a_persons_menu_opens_the_wall_on_them_while_media_wall_is_on() {
    crate::tests::install_fonts();
    let (mut app, _folder) = in_general();
    let offered = |app: &mut App| {
        let at = Point::new(300.0, 200.0);
        let menu = crate::person_menu::CONTEXT_MENU;
        let _ = crate::person_menu::open_person_menu(app, "4", at, menu);
        crate::menu_folds::unfold_all(app);
        let rows = &app.win.menu.as_ref().expect("a menu").rows;
        rows.iter().any(|row| row.label == "Their files and links")
    };
    assert!(!offered(&mut app), "off");
    app.layout.prefs.media_wall = Some(true);
    assert!(offered(&mut app));
    let _ = crate::person_wall::choose(&mut app, &format!("4|{GENERAL}"));
    let wall = app.client.state().media_wall.as_ref().expect("open");
    let person = wall.person.as_ref().expect("theirs");
    assert_eq!((person.id.as_str(), wall.kind), ("4", WallKind::All));
    let _ = app.told_stream_proof(true, 1);
    assert!(app.client.state().media_wall.is_none(), "screen shared");
    assert!(crate::person_wall::person_rows(&app, "4").is_empty());
}

#[test]
fn links_are_rows_and_a_spoiler_stays_covered() {
    crate::tests::install_fonts();
    let (mut app, _folder) = in_general();
    open(&mut app);
    for words in [
        "Files and links from Dave",
        "Links",
        "A good page",
        "From the Lounge",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "The ending"));
    assert!(shows(&app, "Hidden: a spoiler."));
    // A click on it goes to its message, where it can be shown.
    let _ = app.update(Message::MediaWall(Event::Show(1)));
    assert!(app.client.state().media_wall.is_none());
    // The viewer has nothing to step to among links.
    open(&mut app);
    let _ = app.update(Message::MediaWall(Event::Step(1)));
    assert!(app.icon.is_none());
}

/// A title may read as another address: only a row that shows where it goes
/// opens at once.
#[test]
fn a_titled_link_asks_where_it_goes_first() {
    crate::tests::install_fonts();
    let (mut app, _folder) = in_general();
    open(&mut app);
    change(&mut app, |state| {
        let wall = state.media_wall.as_mut().expect("open");
        let link = wall.items[0].link.as_mut().expect("a link");
        link.title = "https://bank.example".into();
    });
    let _ = app.update(Message::MediaWall(Event::Show(0)));
    let page = "https://site.example/page";
    assert_eq!(app.leaving.as_deref(), Some(page));
    assert!(app.client.state().media_wall.is_some(), "still under it");
}

#[test]
fn what_a_locked_channel_holds_is_left_out() {
    crate::tests::install_fonts();
    let (mut app, _folder) = in_general();
    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "14".into());
    open(&mut app);
    assert!(shows(&app, "A good page"));
    assert!(!shows(&app, "From the Lounge"));
}

/// A conversation's own wall has no links to offer.
#[test]
fn a_conversations_wall_is_as_it_was() {
    let mut wall = MediaWall::default();
    assert_eq!(crate::person_wall::kinds(&wall), WallKind::ALL);
    assert_eq!(crate::person_wall::title(&wall), "Media Wall");
    wall.person = Some(WallPerson::default());
    assert!(crate::person_wall::kinds(&wall).contains(&WallKind::Links));
}
