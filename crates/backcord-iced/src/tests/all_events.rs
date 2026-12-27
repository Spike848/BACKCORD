//! The All Events page: off the DM list until turned on, every server's
//! events in one list, its search and choices, and a click opening the
//! event's own server's dialog.

use std::sync::Arc;

use backcord_core::{
    application::{Action, DmScreen, EventsShown, Navigation},
    chat::ServerEvent,
};

use super::{change, interact, preview, shows};
use crate::{
    all_events::Event,
    app::{App, Message},
    friends,
};

fn page(event: Event) -> Message {
    Message::Friends(friends::Event::AllEvents(event))
}

/// The preview with an event in each of its first two servers, on the page.
fn opened() -> (App, tempfile::TempDir, String) {
    let (mut app, folder) = preview();
    let now = i64::try_from(backcord_core::clock::now_ms() / 1000).expect("now");
    let event = |id: &str, name: &str, active| ServerEvent {
        id: id.into(),
        name: name.into(),
        start: now + 40 * 86_400,
        active,
        mine: active,
        ..ServerEvent::default()
    };
    change(&mut app, |state| {
        assert!(state.servers.len() > 1);
        Arc::make_mut(&mut state.servers[0]).events = vec![event("901", "Quiz of March", false)];
        Arc::make_mut(&mut state.servers[1]).events = vec![event("902", "Picnic", true)];
    });
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Events));
    let _ = app.sync();
    assert_eq!(friends::dm_screen(&app), Some(DmScreen::Events));
    let second = app.client.state().servers[1].id.clone();
    (app, folder, second)
}

#[test]
fn the_page_lists_every_servers_events_and_narrows_them() {
    let (mut app, _folder, _) = opened();
    assert!(shows(&app, "Quiz of March") && shows(&app, "Picnic"));
    let _ = app.update(page(Event::Search("quiz".into())));
    assert!(shows(&app, "Quiz of March") && !shows(&app, "Picnic"));
    let _ = app.update(page(Event::Search("nothing like it".into())));
    assert!(shows(&app, "No event matches that."));
    let _ = app.update(page(Event::Search(String::new())));
    for shown in [EventsShown::Interested, EventsShown::UnderWay] {
        let _ = app.update(page(Event::Show(shown)));
        assert!(!shows(&app, "Quiz of March") && shows(&app, "Picnic"));
    }
}

#[test]
fn a_click_opens_the_events_own_servers_dialog() {
    let (mut app, _folder, server) = opened();
    interact(&mut app, |ui| {
        ui.click("Picnic").expect("the event");
    });
    let dialog = app.client.state().events_dialog.as_ref();
    assert_eq!(dialog.map(|dialog| &dialog.server), Some(&server));
}

#[test]
fn with_no_events_the_page_says_so() {
    let (mut app, _folder, _) = opened();
    change(&mut app, |state| {
        for server in &mut state.servers {
            Arc::make_mut(server).events.clear();
        }
    });
    assert!(shows(&app, "No events coming up"));
}

#[test]
fn its_row_waits_for_its_switch() {
    let mut prefs = crate::layout::Prefs::default();
    assert!(!crate::sidebar::Extras::of(&prefs).all_events);
    prefs.tweaks.insert("all_events".into(), true);
    assert!(crate::sidebar::Extras::of(&prefs).all_events);
}
