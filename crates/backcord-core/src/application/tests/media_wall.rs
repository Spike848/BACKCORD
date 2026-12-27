//! The media wall: a conversation's files found a page at a time, and the
//! pictures near its view alone.

use super::*;
use crate::{
    application::WallKind,
    chat::{Attachment, WallFound, WallItem},
};

const CHANNEL: &str = "discord:10:11";

/// What the effects ask the wall's search for.
fn asked(effects: &[Effect]) -> Vec<(String, String, u32)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::MediaWall {
                place,
                query,
                offset,
            })) => Some((place.clone(), query.clone(), *offset)),
            _ => None,
        })
        .collect()
}

/// The pictures the effects download, and those they call off.
fn pictures(effects: &[Effect]) -> (Vec<String>, Vec<String>) {
    let (mut wanted, mut off) = (vec![], vec![]);
    for effect in effects {
        match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) => {
                wanted.extend(urls.iter().cloned());
            }
            Effect::Backend(Command::Discord(DiscordCommand::CancelPictures(urls))) => {
                off.extend(urls.iter().cloned());
            }
            _ => {}
        }
    }
    (wanted, off)
}

fn file(item: &str, name: &str, edit: fn(&mut Attachment)) -> WallItem {
    let mut attachment = Attachment {
        name: name.into(),
        ..Default::default()
    };
    edit(&mut attachment);
    let mut message = message(item, false);
    message.attachments = vec![attachment];
    WallItem {
        room: CHANNEL.into(),
        message: Arc::new(message),
        index: 0,
        thumb: None,
        view: None,
        link: None,
        above: None,
    }
}

/// A page of `items` for `query` in the server, `total` messages in all.
fn page(query: &str, offset: u32, total: u32, items: Vec<WallItem>) -> Event {
    Event::MediaWall {
        place: "discord:10".into(),
        query: query.into(),
        offset,
        result: Ok(WallFound::Page {
            total,
            items,
            indexing_older: false,
        }),
    }
}

fn names(app: &Application) -> Vec<&str> {
    app.state
        .media_wall
        .iter()
        .flat_map(|wall| &wall.items)
        .filter_map(WallItem::attachment)
        .map(|file| file.name.as_str())
        .collect()
}

#[test]
fn it_searches_the_channel_in_its_server_and_a_dm_on_its_own() {
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenMediaWall(CHANNEL.into()));
    assert_eq!(
        asked(&effects),
        [("discord:10".to_owned(), "in:11 has: file".to_owned(), 0)]
    );
    let effects = app.dispatch(Action::OpenMediaWall("discord:@me:30".into()));
    assert_eq!(
        asked(&effects),
        [("discord:@me:30".to_owned(), "has: file".to_owned(), 0)]
    );
    let effects = app.dispatch(Action::MediaWallKind(WallKind::Pictures));
    assert_eq!(
        asked(&effects),
        [("discord:@me:30".to_owned(), "has: image".to_owned(), 0)]
    );
    app.dispatch(Action::CloseMediaWall);
    assert!(app.state.media_wall.is_none());
    // Another network's conversation has no search of Discord's.
    let effects = app.dispatch(Action::OpenMediaWall("!room:matrix.org".into()));
    assert!(asked(&effects).is_empty());
    assert!(app.state.media_wall.is_none());
}

#[test]
fn pages_come_one_at_a_time_and_a_file_shows_once() {
    let mut app = discord_server();
    let query = "in:11 has: file";
    app.dispatch(Action::OpenMediaWall(CHANNEL.into()));
    assert!(
        asked(&app.dispatch(Action::MoreMediaWall)).is_empty(),
        "one is on its way"
    );
    // Another query's answer isn't this wall's.
    app.apply(page(
        "in:12 has: file",
        0,
        30,
        vec![file("m1", "x.zip", |_| {})],
    ));
    assert!(names(&app).is_empty());
    app.apply(page(
        query,
        0,
        30,
        vec![file("m9", "a.zip", |_| {}), file("m8", "b.zip", |_| {})],
    ));
    assert_eq!(names(&app), ["a.zip", "b.zip"]);
    let effects = app.dispatch(Action::MoreMediaWall);
    assert_eq!(
        asked(&effects),
        [("discord:10".to_owned(), query.to_owned(), 25)]
    );
    // It fails: what came stays, and the same page is asked for again.
    app.apply(Event::MediaWall {
        place: "discord:10".into(),
        query: query.into(),
        offset: 25,
        result: Err("No answer".into()),
    });
    assert_eq!(names(&app).len(), 2);
    let wall = app.state.media_wall.as_ref().expect("the wall");
    assert_eq!(wall.error.as_deref(), Some("No answer"));
    let effects = app.dispatch(Action::MoreMediaWall);
    assert_eq!(asked(&effects).first().map(|asked| asked.2), Some(25));
    // A message sent since moved one of the last page's into this one.
    app.apply(page(
        query,
        25,
        30,
        vec![file("m8", "b.zip", |_| {}), file("m7", "c.zip", |_| {})],
    ));
    assert_eq!(names(&app), ["a.zip", "b.zip", "c.zip"]);
    assert!(
        asked(&app.dispatch(Action::MoreMediaWall)).is_empty(),
        "that was the last"
    );
}

#[test]
fn files_alone_leave_out_the_pictures_and_videos_found_with_them() {
    let mut app = discord_server();
    app.dispatch(Action::OpenMediaWall(CHANNEL.into()));
    app.dispatch(Action::MediaWallKind(WallKind::Files));
    app.apply(page(
        "in:11 has: file",
        0,
        3,
        vec![
            file("m3", "a.png", |file| file.image = true),
            file("m2", "b.mp4", |file| file.video = true),
            file("m1", "c.zip", |_| {}),
        ],
    ));
    assert_eq!(names(&app), ["c.zip"]);
}

#[test]
fn only_the_pictures_near_the_view_are_kept() {
    let mut app = discord_server();
    app.dispatch(Action::OpenMediaWall(CHANNEL.into()));
    let near =
        |urls: &[&str]| Action::MediaWallNear(urls.iter().map(|url| (*url).to_owned()).collect());
    let effects = app.dispatch(near(&["https://x/a#wall", "https://x/b#wall"]));
    assert_eq!(
        pictures(&effects).0,
        ["https://x/a#wall", "https://x/b#wall"]
    );
    assert!(
        pictures(&app.dispatch(near(&["https://x/a#wall", "https://x/b#wall"])))
            .0
            .is_empty(),
        "the same ones aren't asked for again"
    );
    // The first came; both are scrolled away from.
    app.state
        .pictures
        .insert("https://x/a#wall".into(), Arc::default());
    let effects = app.dispatch(near(&["https://x/c#wall"]));
    let (wanted, off) = pictures(&effects);
    assert_eq!(wanted, ["https://x/c#wall"]);
    assert_eq!(off, ["https://x/b#wall"]);
    assert!(!app.state.pictures.contains_key("https://x/a#wall"));
    let effects = app.dispatch(Action::CloseMediaWall);
    assert_eq!(pictures(&effects).1, ["https://x/c#wall"]);
}
