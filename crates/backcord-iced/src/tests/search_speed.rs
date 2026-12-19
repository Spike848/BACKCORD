//! The quick switcher and the DM list's filter on a large account: each
//! letter typed and each frame drawn stay quick, and what they find is
//! matched as Discord's is, fancy letters and accents too.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::chat::{ChatRoom, ChatServer, Friend};

use super::{change, present, preview, shows};
use crate::{
    app::{App, Message},
    sidebar::Event as SideEvent,
    switcher::Event as SwitcherEvent,
};

/// A made-up name of `parts` syllables, the same for the same `seed`.
fn name(seed: usize, parts: usize) -> String {
    const SYLLABLES: [&str; 16] = [
        "ka", "ri", "no", "ve", "lu", "ma", "to", "se", "gen", "ral", "bo", "ann", "ze", "pi",
        "dra", "go",
    ];
    let mut seed = seed.wrapping_mul(2_654_435_761) ^ 0x9e37;
    (0..parts)
        .map(|_| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            SYLLABLES[(seed >> 33) % SYLLABLES.len()]
        })
        .collect()
}

/// The preview with 5,000 DMs more, and 300 servers of 67 channels each.
pub(super) fn crowded() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        let dm: ChatRoom = state
            .rooms
            .iter()
            .find(|room| room.direct)
            .map(|room| (**room).clone())
            .expect("a DM");
        let channel: ChatRoom = state
            .rooms
            .iter()
            .find(|room| !room.direct && !room.voice)
            .map(|room| (**room).clone())
            .expect("a channel");
        for index in 0..5_000 {
            state.rooms.push(Arc::new(ChatRoom {
                id: format!("discord:@me:{index}"),
                name: name(index, 3),
                person: Some(format!("u{index}")),
                ..dm.clone()
            }));
        }
        for server in 0..300 {
            let mut channels = Vec::new();
            for at in 0..67 {
                let id = format!("discord:g{server}:{server}-{at}");
                channels.push(id.clone());
                state.rooms.push(Arc::new(ChatRoom {
                    id,
                    name: format!("{}-{}", name(server * 100 + at, 2), name(at, 1)),
                    ..channel.clone()
                }));
            }
            state.servers.push(Arc::new(ChatServer {
                id: format!("discord:g{server}"),
                name: name(server + 77_777, 2),
                channels,
                ..ChatServer::default()
            }));
        }
    });
    (app, folder)
}

/// How long `work` takes after `ready`, the slowest of three.
fn timed(app: &mut App, ready: impl Fn(&mut App), work: impl Fn(&mut App)) -> Duration {
    (0..3)
        .map(|_| {
            ready(app);
            let started = Instant::now();
            work(app);
            started.elapsed()
        })
        .max()
        .unwrap_or_default()
}

/// What each step may take at most: far above what it takes with the fast
/// profile, which the test prints, so that a slow or busy machine passes
/// and a search made slow again doesn't.
fn bound(millis: u64) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        millis * 20
    } else {
        millis
    })
}

#[test]
fn the_switcher_and_the_dm_filter_stay_quick_on_a_large_account() {
    let (mut app, _folder) = crowded();
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let mut typed = String::new();
    for letter in ['k', 'a', 'r', ' ', 'g'] {
        typed.push(letter);
        // Each letter typed searches again: the search without it, then
        // with it.
        let before = typed[..typed.len() - 1].to_owned();
        let keystroke = timed(
            &mut app,
            |app| {
                let _ = app.update(Message::Switcher(SwitcherEvent::Search(before.clone())));
            },
            |app| {
                let _ = app.update(Message::Switcher(SwitcherEvent::Search(typed.clone())));
            },
        );
        let frame = timed(&mut app, |_| {}, |app| drop(app.view()));
        let arrow = timed(
            &mut app,
            |_| {},
            |app| {
                let _ = app.update(Message::Switcher(SwitcherEvent::Step(1)));
            },
        );
        eprintln!(
            "switcher {typed:?}: {} found, keystroke {keystroke:?}, frame {frame:?}, arrow {arrow:?}",
            app.quick.places.len()
        );
        assert!(keystroke < bound(150), "{typed:?}: {keystroke:?}");
        assert!(frame < bound(60), "{typed:?}: {frame:?}");
        assert!(arrow < bound(20), "{typed:?}: {arrow:?}");
    }
    let _ = app.update(Message::Switcher(SwitcherEvent::Close));
    // The DM list's filter, each letter.
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.sync();
    for filter in ["k", "ka", "kar", "karo"] {
        let before = &filter[..filter.len() - 1];
        let keystroke = timed(
            &mut app,
            |app| {
                let _ = app.update(Message::Side(SideEvent::Filter(before.into())));
                let _ = app.sync();
            },
            |app| {
                let _ = app.update(Message::Side(SideEvent::Filter(filter.into())));
                let _ = app.sync();
            },
        );
        let frame = timed(&mut app, |_| {}, |app| drop(app.view()));
        eprintln!("dm filter {filter:?}: keystroke {keystroke:?}, frame {frame:?}");
        assert!(keystroke < bound(150), "{filter:?}: {keystroke:?}");
        assert!(frame < bound(60), "{filter:?}: {frame:?}");
    }
}

#[test]
fn the_switcher_finds_fancy_names_lights_what_matched_and_starts_a_friends_dm() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let dm: ChatRoom = state
            .rooms
            .iter()
            .find(|room| room.direct)
            .map(|room| (**room).clone())
            .expect("a DM");
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:@me:fancy".into(),
            name: "꧁ᴄᴇɴᴇʀᴇ꧂".into(),
            person: Some("71".into()),
            ..dm
        }));
        state.friends.push(Friend {
            id: "72".into(),
            name: "Zoë Cenerentola".into(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: Default::default(),
            since: None,
        });
    });
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("cenere".into())));
    let names: Vec<&str> = app
        .quick
        .places
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    // The DM by its whole name, in small capitals; the friend with no DM by
    // a word's start.
    assert_eq!(names, ["꧁ᴄᴇɴᴇʀᴇ꧂", "Zoë Cenerentola"]);
    let fancy = &app.quick.places[0];
    assert_eq!(&fancy.name[fancy.marks[0].clone()], "ᴄᴇɴᴇʀᴇ");
    let friend = &app.quick.places[1];
    assert_eq!(&friend.name[friend.marks[0].clone()], "Cenere");
    assert!(shows(&app, "Zoë Cenerentola"), "the name still reads whole");
    // @ looks for people only, accents and case aside.
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("@ZOE".into())));
    let names: Vec<&str> = app
        .quick
        .places
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    assert_eq!(names, ["Zoë Cenerentola"]);
    // Enter on a friend with no DM goes to them: their DM opens, or starts.
    let _ = app.update(Message::Switcher(SwitcherEvent::Go));
    assert!(app.client.state().switcher.is_none());
    // The DM list's filter matches the fancy name by plain letters.
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.sync();
    let _ = app.update(Message::Side(SideEvent::Filter("Cenere".into())));
    let _ = app.sync();
    let rows: Vec<String> = app
        .sidebar
        .rows
        .iter()
        .filter_map(|row| match row {
            crate::sidebar::SideRow::Room(room) => Some(room.name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(rows, ["꧁ᴄᴇɴᴇʀᴇ꧂"]);
}

#[test]
fn the_switcher_makes_only_the_rows_in_view() {
    let (mut app, _folder) = crowded();
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("ka".into())));
    let places = app.quick.places.len();
    assert!(places >= 40, "{places} found");
    let first = app.quick.places[0].name.clone();
    let last = app.quick.places[places - 1].name.clone();
    assert!(shows(&app, &first));
    assert!(!present(&app, &last), "the last row isn't made out of view");
    // Down to the last: the list follows, and its row is made (the scroll
    // there is a task, which doesn't run here).
    for _ in 1..places {
        let _ = app.update(Message::Switcher(SwitcherEvent::Step(1)));
    }
    assert!(present(&app, &last));
    assert!(!present(&app, &first), "nor the first, out of view now");
}
