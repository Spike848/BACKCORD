//! What the window makes again as the account changes, and doesn't: a
//! change nothing on screen shows leaves the lists as they are, and at
//! rest nothing is made at all.

use std::sync::Arc;

use backcord_core::{
    application::{Action, Navigation},
    chat::{ChatRoom, Favorite},
};

use super::{change, preview};
use crate::app::{App, Message};

/// Room `id` changed as a snapshot would, with nothing but the rooms, and
/// how many times the rail and the sidebar were made for it.
fn made_for(app: &mut App, id: &str, with: impl FnOnce(&mut ChatRoom)) -> (u32, u32) {
    let before = app.lists_seen.made;
    let state = &mut app.client.app.state;
    let room = state
        .rooms
        .iter_mut()
        .find(|room| room.id == id)
        .expect("listed");
    with(Arc::make_mut(room));
    state.list_changes += 1;
    let _ = app.sync();
    let after = app.lists_seen.made;
    (after.0 - before.0, after.1 - before.1)
}

/// The preview with the server that has "games" open, and both that
/// channel and the DM "riley" unread.
fn in_a_server() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    let server = app
        .client
        .state()
        .servers
        .iter()
        .find(|server| server.channels.iter().any(|channel| channel == "games"))
        .map(|server| server.id.clone())
        .expect("the preview's server");
    app.client
        .dispatch(Action::Navigate(Navigation::Server(server)));
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = u64::from(room.id == "games" || room.id == "riley");
            room.mentions = 0;
        }
    });
    (app, folder)
}

#[test]
fn a_change_makes_again_only_the_list_that_shows_it() {
    let (mut app, _folder) = in_a_server();
    assert_eq!(
        made_for(&mut app, "riley", |room| room.muted = false),
        (0, 0),
        "nothing changed"
    );
    assert_eq!(
        made_for(&mut app, "riley", |room| room.unread = 2),
        (1, 0),
        "a DM's count is the rail's"
    );
    assert_eq!(
        made_for(&mut app, "games", |room| room.unread = 2).0,
        0,
        "a channel already unread marks its server no more"
    );
    assert_eq!(
        made_for(&mut app, "games", |room| room.mentions = 1),
        (1, 1),
        "a mention is on both"
    );
    // What was kept is what would have been made.
    let (rail, side) = (app.rail.items.clone(), app.sidebar.rows.clone());
    app.make_lists();
    assert!(app.rail.items == rail, "the rail");
    assert!(app.sidebar.rows == side, "the sidebar");
}

#[test]
fn the_favorites_are_made_again_only_for_what_they_show() {
    let (mut app, _folder) = in_a_server();
    let post = app
        .client
        .state()
        .rooms
        .iter()
        .find(|room| !room.direct && !room.voice && room.id != "games")
        .map(|room| room.id.clone())
        .expect("another channel");
    change(&mut app, |state| {
        state.favorites = vec![Favorite {
            id: "games".into(),
            ..Favorite::default()
        }];
        // The favorite as a forum, the other channel as a post in it.
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.forum |= room.id == "games";
            if room.id == post {
                room.parent = Some("games".into());
            }
        }
    });
    app.client.dispatch(Action::Navigate(Navigation::Favorites));
    let _ = app.sync();
    assert_eq!(
        made_for(&mut app, "riley", |room| room.unread = 2).1,
        0,
        "a DM not among them"
    );
    assert_eq!(made_for(&mut app, "games", |room| room.mentions = 1).1, 1);
    let before = app.sidebar.rows.clone();
    assert_eq!(
        made_for(&mut app, &post, |room| room.unread = 1).1,
        1,
        "a forum's row counts its unread posts"
    );
    assert!(app.sidebar.rows != before);
    app.client.app.state.favorites[0].name = "Play".into();
    assert_eq!(
        made_for(&mut app, "riley", |room| room.unread = 3).1,
        1,
        "one named anew"
    );
    assert_eq!(made_for(&mut app, "riley", |room| room.unread = 4).1, 0);
    // What was kept is what would have been made.
    let side = app.sidebar.rows.clone();
    app.make_lists();
    assert!(app.sidebar.rows == side);
}

#[test]
fn the_counts_over_every_room_follow_them() {
    let (mut app, _folder) = in_a_server();
    let window = app.shell.window.expect("open");
    assert_eq!(app.badge_count(), 1, "the unread DM");
    assert_eq!(app.title(window), "BACKCORD");
    made_for(&mut app, "games", |room| room.mentions = 3);
    assert_eq!(app.badge_count(), 4);
    assert_eq!(app.title(window), "(3) BACKCORD");
}

#[test]
fn at_rest_no_list_is_made() {
    let (mut app, _folder) = in_a_server();
    let _ = app.sync();
    let before = app.lists_seen.made;
    for _ in 0..20 {
        let _ = app.update(Message::Nothing);
        let _ = app.sync();
    }
    // What friends are up to is no list's of servers or channels.
    app.client.app.state.friends_moved();
    let _ = app.sync();
    assert_eq!(app.lists_seen.made, before);
    // Who they are may be: a request answered, someone blocked.
    app.client.app.state.people_changed();
    let _ = app.sync();
    assert_eq!(app.lists_seen.made, (before.0 + 1, before.1 + 1));
}
