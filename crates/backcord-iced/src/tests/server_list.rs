//! The server list's, channel list's and DM list's plugins: Hide Servers,
//! Server Pinner, Unread Count Badge, Message Peek, the typing dots' who,
//! and User Voice Show.

use std::sync::Arc;

use backcord_core::application::{Action, MenuChoice, Navigation};
use iced::Point;

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    rail::{HIDDEN, Kind},
    settings::{Event, Pref, Section},
};

/// The rail's servers and folders, by id, in order.
fn rail_ids(app: &App) -> Vec<String> {
    app.rail
        .items
        .iter()
        .filter(|item| {
            matches!(
                item.kind,
                Kind::Server | Kind::Folder { .. } | Kind::Nested { .. }
            )
        })
        .map(|item| item.id.clone())
        .collect()
}

/// The labels of the menu open, if one is.
fn menu_labels(app: &mut App) -> Vec<String> {
    crate::menu_folds::unfold_all(app);
    app.win
        .menu
        .as_ref()
        .map(|menu| menu.rows.iter().map(|row| row.label.to_string()).collect())
        .unwrap_or_default()
}

fn server_menu(app: &mut App, id: &str) -> Vec<String> {
    let _ = crate::place_menus::open_place_menu(app, id, Point::new(10.0, 10.0), false);
    menu_labels(app)
}

/// A preference set as Settings' Extra Features sets it, Settings closed
/// again unless it was open.
fn set(app: &mut App, pref: Pref) {
    let open = app.win.settings.get().is_some();
    if !open {
        let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    }
    let _ = app.update(Message::Settings(Event::Pref(pref)));
    if !open {
        let _ = app.update(Message::Settings(Event::Close));
    }
}

#[test]
fn hidden_servers_leave_the_rail_and_the_switcher_until_shown_again() {
    let (mut app, _folder) = preview();
    assert!(
        !server_menu(&mut app, "coop").contains(&"Hide Server".to_owned()),
        "off unless turned on"
    );
    app.win.menu = None;
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    for name in [
        "Hide Servers",
        "Server Pinner",
        "Unread Count Badge",
        "Message Peek",
    ] {
        let _ = app.update(Message::Settings(Event::PluginSearch(name.into())));
        assert!(shows(&app, name), "{name}");
    }
    set(&mut app, Pref::HideServers(true));
    let _ = app.update(Message::Settings(Event::Close));
    assert!(server_menu(&mut app, "coop").contains(&"Hide Server".to_owned()));
    let _ = crate::place_menus::choose_place(&mut app, "coop".into(), MenuChoice::HideServer);
    assert_eq!(app.layout.prefs.hidden_servers, ["coop"]);
    assert_eq!(rail_ids(&app), ["friends"]);
    // Nor in the quick switcher, with its channels.
    let _ = app.update(Message::Switcher(crate::switcher::Event::Toggle));
    let _ = app.update(Message::Switcher(crate::switcher::Event::Search(
        "co".into(),
    )));
    assert!(
        app.quick.places.iter().all(|found| found.id != "coop"),
        "{:?}",
        app.quick
            .places
            .iter()
            .map(|found| &found.id)
            .collect::<Vec<_>>()
    );
    let _ = app.update(Message::Switcher(crate::switcher::Event::Search(
        "looking".into(),
    )));
    assert!(app.quick.places.is_empty());
    let _ = app.update(Message::Switcher(crate::switcher::Event::Close));
    // Their folder at the rail's end opens on them, and offers them back.
    set(&mut app, Pref::HiddenServersFolder(true));
    assert_eq!(rail_ids(&app), ["friends", HIDDEN]);
    let _ = app.update(Message::Rail(crate::rail::Event::Folder(HIDDEN.into())));
    assert_eq!(rail_ids(&app), ["friends", HIDDEN, "coop"]);
    assert!(server_menu(&mut app, "coop").contains(&"Show Server".to_owned()));
    app.win.menu = None;
    // Settings lists them to show again.
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::HideServers,
    ))));
    assert!(shows(&app, "Co-op crew"));
    set(&mut app, Pref::ShowServer("coop".into()));
    assert!(app.layout.prefs.hidden_servers.is_empty());
    assert!(shows(
        &app,
        "No server is hidden. Hide one from its menu in the server list."
    ));
    assert_eq!(rail_ids(&app), ["friends", "coop"]);
}

#[test]
fn pinned_servers_stay_at_the_top_of_the_rail_in_the_order_pinned() {
    let (mut app, _folder) = preview();
    assert_eq!(rail_ids(&app), ["friends", "coop"]);
    set(&mut app, Pref::ServerPinner(true));
    assert!(server_menu(&mut app, "coop").contains(&"Pin to Top".to_owned()));
    let _ = crate::place_menus::choose_place(&mut app, "coop".into(), MenuChoice::PinServer);
    assert_eq!(app.layout.prefs.pinned_servers, ["coop"]);
    assert_eq!(rail_ids(&app), ["coop", "friends"]);
    assert!(server_menu(&mut app, "coop").contains(&"Unpin from Top".to_owned()));
    // A pinned server held and moved stays where it's pinned.
    let local = crate::rail::Local::of(&app.layout);
    assert!(local.placed("coop") && !local.placed("friends"));
    // Off, Discord's order is back; on again, the pins are too.
    set(&mut app, Pref::ServerPinner(false));
    assert_eq!(rail_ids(&app), ["friends", "coop"]);
    set(&mut app, Pref::ServerPinner(true));
    assert_eq!(rail_ids(&app), ["coop", "friends"]);
    let _ = crate::place_menus::choose_place(&mut app, "coop".into(), MenuChoice::UnpinServer);
    assert_eq!(rail_ids(&app), ["friends", "coop"]);
}

#[test]
fn the_servers_keys_follow_the_rail_past_hidden_servers_and_pinned_ones_first() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    let (mut app, _folder) = preview();
    let down_from = |app: &mut App, place: Navigation| {
        app.client.dispatch(Action::Navigate(place));
        let _ = app.sync();
        let _ = app.update(Message::Key(
            Key::Named(Named::ArrowDown),
            Modifiers::CTRL | Modifiers::ALT,
        ));
        app.client.state().navigation.clone()
    };
    let server = |id: &str| Navigation::Server(id.into());
    app.layout.prefs.server_pinner = Some(true);
    app.layout.prefs.pinned_servers = vec!["gone".into(), "coop".into()];
    assert_eq!(
        down_from(&mut app, Navigation::DirectMessages),
        server("coop"),
        "pinned, so first"
    );
    assert_eq!(down_from(&mut app, server("coop")), server("friends"));
    app.layout.prefs.hide_servers = Some(true);
    app.layout.prefs.hidden_servers = vec!["coop".into()];
    assert_eq!(
        down_from(&mut app, Navigation::DirectMessages),
        server("friends")
    );
    assert_eq!(
        down_from(&mut app, server("friends")),
        Navigation::DirectMessages,
        "past the hidden one"
    );
}

#[test]
fn a_channel_shows_how_many_messages_are_unread() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::Server("friends".into())));
    let counted = |app: &mut App, count| {
        change(app, |state| {
            let room = state
                .rooms
                .iter_mut()
                .map(Arc::make_mut)
                .find(|room| room.id == "games")
                .expect("#games");
            room.unread = 1;
            room.unread_count = Some(count);
        });
    };
    counted(&mut app, (3, true));
    assert!(!shows(&app, "3+"), "off unless turned on");
    set(&mut app, Pref::UnreadCountBadge(true));
    assert!(shows(&app, "3+"));
    counted(&mut app, (75, false));
    assert!(shows(&app, "50+"));
    // A muted server's count shows only when asked.
    change(&mut app, |state| {
        Arc::make_mut(&mut state.servers[0]).muted = true;
    });
    assert!(!shows(&app, "50+"));
    set(&mut app, Pref::UnreadCountMuted(true));
    assert!(shows(&app, "50+"));
}

#[test]
fn a_dm_peeks_at_its_latest_message() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == "sam")
            .expect("Sam's DM");
        room.preview = Some(Box::new(backcord_core::chat::RequestPreview {
            text: "See you at eight".into(),
            at: backcord_core::clock::now_ms(),
            own: true,
            ..Default::default()
        }));
    });
    assert!(
        !shows(&app, "You: See you at eight"),
        "off unless turned on"
    );
    set(&mut app, Pref::MessagePeek(true));
    assert!(shows(&app, "You: See you at eight"));
    // One of files alone says so, in the client's words.
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == "sam")
            .expect("Sam's DM");
        room.preview = Some(Box::new(backcord_core::chat::RequestPreview {
            files: 2,
            at: backcord_core::clock::now_ms(),
            ..Default::default()
        }));
    });
    assert!(shows(&app, "Sent 2 files"));
}

#[test]
fn the_typing_dots_say_who_types() {
    use crate::typing::who_types;
    assert_eq!(who_types(&["Sam".into()]), "Sam is typing...");
    assert_eq!(
        who_types(&["Sam".into(), "Riley".into()]),
        "Sam and Riley are typing..."
    );
    let four: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
    assert_eq!(who_types(&four), "Several people are typing...");
}

#[test]
fn the_member_list_marks_who_is_in_voice() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == "party-voice")
            .expect("the voice channel");
        room.people = vec![backcord_core::chat::VoicePerson {
            id: "riley".into(),
            name: "Riley".into(),
            ..Default::default()
        }];
    });
    assert!(app.roster.voices.is_empty(), "off unless turned on");
    set(&mut app, Pref::UserVoiceShow(true));
    assert_eq!(
        app.roster.voices.get("riley"),
        Some(&("party-voice".into(), "Party".into(), "Co-op crew".into()))
    );
}
