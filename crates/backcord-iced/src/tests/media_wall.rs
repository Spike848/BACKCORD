//! Media Wall (`media_wall.rs`): its row in a conversation's menu, its
//! tiles by month, and the viewer over it.

use std::sync::Arc;

use backcord_core::{
    application::MediaWall,
    chat::{Attachment, ChatMessage, WallItem},
};
use iced::keyboard::{Key, Modifiers, key::Named};

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    media_wall::Event,
};

const ROOM: &str = "discord:1:2";
/// The middle of October 2026, whatever the time zone.
const OCTOBER: u64 = 1_792_000_000;

fn item(name: &str, picture: bool) -> WallItem {
    let address = |end: &str| picture.then(|| format!("https://media.discordapp.net/{name}{end}"));
    WallItem {
        room: ROOM.into(),
        message: Arc::new(ChatMessage {
            item: format!("item-{name}"),
            author: "Sam".into(),
            timestamp: OCTOBER,
            attachments: vec![Attachment {
                name: name.into(),
                image: picture,
                dimensions: picture.then_some((400, 300)),
                url: Some(format!("https://cdn.discordapp.com/{name}?ex=1").into()),
                ..Default::default()
            }],
            ..Default::default()
        }),
        index: 0,
        thumb: address("#wall"),
        view: address("#view"),
        link: None,
        above: None,
    }
}

/// The wall open on two pictures with a file between them.
fn open(app: &mut App) {
    change(app, |state| {
        let mut wall = MediaWall::default();
        wall.room = ROOM.into();
        wall.items = vec![
            item("a.png", true),
            item("b.zip", false),
            item("c.png", true),
        ];
        wall.pages = 1;
        wall.total = 3;
        state.media_wall = Some(wall);
    });
}

#[test]
fn it_shows_its_files_by_month_and_escape_closes_it() {
    let (mut app, _folder) = preview();
    open(&mut app);
    assert!(shows(&app, "Media Wall"));
    assert!(shows(&app, "October 2026"));
    assert!(shows(&app, "b.zip"));
    assert_eq!(
        app.media_wall.near,
        [
            "https://media.discordapp.net/a.png#wall",
            "https://media.discordapp.net/c.png#wall"
        ],
        "the pictures near the view are asked for"
    );
    let _ = app.key(Key::Named(Named::Escape), Modifiers::default());
    assert!(app.client.state().media_wall.is_none());
    assert!(app.media_wall.near.is_empty());
}

#[test]
fn a_picture_opens_over_it_and_the_arrows_step_past_files() {
    let (mut app, _folder) = preview();
    open(&mut app);
    let viewed = |app: &App| app.icon.as_ref().map(|shown| shown.title.clone());
    let _ = app.update(Message::MediaWall(Event::Show(0)));
    assert_eq!(viewed(&app).as_deref(), Some("a.png"));
    let _ = app.key(Key::Named(Named::ArrowRight), Modifiers::default());
    assert_eq!(viewed(&app).as_deref(), Some("c.png"));
    let _ = app.key(Key::Named(Named::ArrowRight), Modifiers::default());
    assert_eq!(viewed(&app).as_deref(), Some("c.png"), "the last");
    let _ = app.key(Key::Named(Named::Escape), Modifiers::default());
    assert!(app.icon.is_none());
    assert!(
        app.client.state().media_wall.is_some(),
        "Escape goes back to the wall"
    );
}

/// What Mass Mention Shield or a spoiler covers in the chat is covered here,
/// and not asked for, until it's shown there.
#[test]
fn what_the_chat_covers_is_covered_until_its_shown() {
    use backcord_core::mention::{Mentioned, Target};
    let (mut app, _folder) = preview();
    open(&mut app);
    change(&mut app, |state| {
        let wall = state.media_wall.as_mut().expect("open");
        for at in [0, 1] {
            Arc::make_mut(&mut wall.items[at].message).mentions = vec![Mentioned {
                text: "@everyone".into(),
                target: Target::Everyone,
                color: None,
                at: vec![],
            }];
        }
        Arc::make_mut(&mut wall.items[2].message).attachments[0].spoiler = true;
    });
    assert!(app.media_wall.near.is_empty());
    assert!(!shows(&app, "b.zip"));
    let revealed = &mut app.timeline.revealed;
    revealed.insert(crate::message::cover_key("item-a.png", "shield"));
    revealed.insert(crate::message::cover_key("item-b.zip", "shield"));
    revealed.insert(crate::message::reveal_key("item-c.png", 0));
    let _ = app.sync();
    assert_eq!(app.media_wall.near.len(), 2);
    assert!(shows(&app, "b.zip"));
}

/// The words under the rows change height as a page comes, which reads as a
/// scroll: a page with nothing to show mustn't bring the next by itself.
#[test]
fn a_page_with_nothing_new_brings_no_other_until_its_scrolled() {
    use crate::media_wall::{ask_more, due};
    let (mut app, _folder) = preview();
    open(&mut app);
    change(&mut app, |state| {
        state.media_wall.as_mut().expect("open").total = 500;
    });
    app.media_wall.look_at(0.0, 400.0);
    assert!(due(&app, 0.0), "the first page showed files");
    assert!(!due(&app, 400.0), "far from the end");
    ask_more(&mut app);
    let came = |app: &mut App, items: Vec<WallItem>| {
        change(app, |state| {
            let wall = state.media_wall.as_mut().expect("open");
            wall.loading = false;
            wall.pages += 1;
            wall.items.extend(items);
        });
    };
    came(&mut app, vec![]);
    assert!(!due(&app, 0.0), "Load more waits");
    app.media_wall.look_at(40.0, 400.0);
    assert!(due(&app, 0.0), "scrolled");
    ask_more(&mut app);
    came(&mut app, vec![item("d.png", true)]);
    assert!(due(&app, 0.0), "one more file showed");
}

#[test]
fn a_file_or_the_viewers_jump_closes_it() {
    let (mut app, _folder) = preview();
    open(&mut app);
    let _ = app.update(Message::MediaWall(Event::Show(1)));
    assert!(app.icon.is_none(), "no viewer for a file");
    assert!(app.client.state().media_wall.is_none());
    open(&mut app);
    let _ = app.update(Message::MediaWall(Event::Show(0)));
    let _ = app.update(Message::MediaWall(Event::Jump(0)));
    assert!(app.icon.is_none());
    assert!(app.client.state().media_wall.is_none());
}

/// A chat Password Protect locks, or a shared screen: neither shows on the
/// wall, opened from the menu or open since before.
#[test]
fn it_never_shows_a_locked_chat_nor_a_shared_screen() {
    use crate::tests::header::in_general;
    let (mut app, _folder) = in_general();
    let room = || "discord:10:11".to_owned();
    let _ = app.update(Message::MediaWall(Event::Open(room())));
    assert!(app.client.state().media_wall.is_some(), "open to anyone");

    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "11".into());
    let _ = app.sync();
    assert!(app.client.state().media_wall.is_none(), "locked since");
    let _ = app.update(Message::MediaWall(Event::Open(room())));
    assert!(app.client.state().media_wall.is_none(), "asks first");

    app.layout.prefs.look_on.remove("password_protect");
    let _ = app.update(Message::MediaWall(Event::Open(room())));
    assert!(app.client.state().media_wall.is_some());
    let _ = app.told_stream_proof(true, 1);
    assert!(app.client.state().media_wall.is_none(), "screen shared");
}
