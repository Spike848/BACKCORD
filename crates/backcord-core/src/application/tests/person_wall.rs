//! The media wall of one person's files and links: where it searches, by
//! their id, and that only its own answers count.

use super::*;
use crate::{
    application::{WallKind, WallPerson},
    chat::{WallFound, WallItem, WallLink},
};

const GENERAL: &str = "discord:10:11";

fn open(place: &str, id: &str) -> Action {
    Action::OpenPersonWall {
        place: place.into(),
        person: WallPerson {
            id: id.into(),
            name: "in:general Dave".into(),
        },
    }
}

/// What the effects ask the wall's search for.
fn searches(effects: &[Effect]) -> Vec<(&str, &str, u32)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::MediaWall {
                place,
                query,
                offset,
            })) => Some((place.as_str(), query.as_str(), *offset)),
            _ => None,
        })
        .collect()
}

fn link(room: &str, item: &str, index: usize) -> WallItem {
    WallItem {
        room: room.into(),
        message: Arc::new(message(item, false)),
        index,
        thumb: None,
        view: None,
        link: Some(WallLink {
            url: format!("https://{item}.example/{index}"),
            ..WallLink::default()
        }),
        above: None,
    }
}

fn answer(query: &str, offset: u32, items: Vec<WallItem>) -> Event {
    Event::MediaWall {
        place: "discord:10".into(),
        query: query.into(),
        offset,
        result: Ok(WallFound::Page {
            total: 30,
            items,
            indexing_older: false,
        }),
    }
}

fn urls(app: &Application) -> Vec<&str> {
    app.state
        .media_wall
        .iter()
        .flat_map(|wall| &wall.items)
        .filter_map(|item| item.link.as_ref())
        .map(|link| link.url.as_str())
        .collect()
}

#[test]
fn it_searches_a_dm_or_a_whole_server_by_id() {
    let mut app = discord_server();
    let effects = app.dispatch(open("discord:@me:30", "4"));
    assert_eq!(
        searches(&effects),
        [("discord:@me:30", "from:4 has: file", 0)]
    );
    for place in [GENERAL, "discord:10"] {
        let effects = app.dispatch(open(place, "4"));
        assert_eq!(searches(&effects), [("discord:10", "from:4 has: file", 0)]);
    }
    let effects = app.dispatch(Action::MediaWallKind(WallKind::Links));
    assert_eq!(
        searches(&effects),
        [("discord:10", "from:4 has: link", 0)],
        "still theirs"
    );
    app.dispatch(Action::CloseMediaWall);
    for (place, id) in [
        ("!room:matrix.org", "4"),
        ("discord:10", "Dave"),
        ("discord:10", ""),
    ] {
        assert!(searches(&app.dispatch(open(place, id))).is_empty());
        assert!(app.state.media_wall.is_none(), "{place} {id}");
    }
}

/// A search nobody waits for any more is stopped; one that ended isn't.
#[test]
fn another_tab_or_person_or_closing_stops_the_search_on_its_way() {
    let stops = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::StopMediaWall))
            )
        })
    };
    let mut app = discord_server();
    assert!(!stops(&app.dispatch(open(GENERAL, "4"))), "none before");
    for next in [
        Action::MediaWallKind(WallKind::Links),
        open(GENERAL, "5"),
        Action::CloseMediaWall,
    ] {
        assert!(stops(&app.dispatch(next)));
    }
    app.dispatch(open(GENERAL, "4"));
    app.apply(answer("from:4 has: file", 0, vec![]));
    assert!(!stops(&app.dispatch(Action::CloseMediaWall)), "it came");
}

#[test]
fn links_show_once_and_anothers_answer_is_dropped() {
    let mut app = discord_server();
    app.dispatch(open(GENERAL, "4"));
    app.dispatch(Action::MediaWallKind(WallKind::Links));
    app.apply(answer(
        "from:5 has: link",
        0,
        vec![link(GENERAL, "late", 0)],
    ));
    assert!(urls(&app).is_empty());
    app.apply(answer(
        "from:4 has: link",
        0,
        vec![link(GENERAL, "m2", 0), link(GENERAL, "m2", 1)],
    ));
    app.dispatch(Action::MoreMediaWall);
    app.apply(answer(
        "from:4 has: link",
        25,
        vec![link(GENERAL, "m2", 1), link("discord:10:13", "m1", 0)],
    ));
    assert_eq!(
        urls(&app),
        [
            "https://m2.example/0",
            "https://m2.example/1",
            "https://m1.example/0"
        ]
    );
    let wall = app.state.media_wall.as_ref().expect("open");
    let rooms: Vec<&str> = wall.rooms.iter().map(|(room, _)| room.as_str()).collect();
    assert_eq!(rooms, [GENERAL, "discord:10:13"]);
}
