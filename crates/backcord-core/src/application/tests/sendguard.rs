//! Undo Send and Confirm Mass Mentions (`application/sendguard_hold.rs`).

use std::time::{Duration, SystemTime};

use super::*;

fn hold(app: &mut Application) -> Vec<Effect> {
    app.dispatch(Action::Sendguard(SendguardAct::Hold(
        SystemTime::now() + Duration::from_secs(5),
    )))
}

fn sends(effects: &[Effect]) -> Vec<&Command> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(command @ Command::Send { .. }) => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn a_held_message_leaves_the_composer_and_goes_when_let_go() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::SetDraft("Hello".into()));
    let effects = hold(&mut app);
    assert!(sends(&effects).is_empty(), "nothing goes yet");
    assert!(app.state.sending.is_none());
    assert_eq!(app.state.draft(), "", "the composer is free");
    assert!(app.state.compose().is_none());
    let [held] = app.sendguard_held() else {
        panic!("one message held");
    };
    assert_eq!((held.room.as_str(), held.text.as_str()), ("dm", "Hello"));
    let id = held.id;
    // The next message is written meanwhile.
    app.dispatch(Action::SetDraft("Next".into()));
    let effects = app.dispatch(Action::Sendguard(SendguardAct::Release {
        id,
        not_before: None,
    }));
    let [Command::Send { body, reply, .. }] = sends(&effects)[..] else {
        panic!("it goes");
    };
    assert_eq!(body, "Hello");
    assert_eq!(reply.as_deref(), Some("e:$bob"), "with its reply");
    assert_eq!(app.state.sending.as_deref(), Some("dm"));
    assert!(app.sendguard_held().is_empty());
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Hello".into(),
        result: Ok(()),
    });
    assert!(app.state.sending.is_none());
    assert_eq!(app.state.draft(), "Next", "what was written since stays");
}

/// What the effects keep as the room's draft, the last of them.
fn kept(effects: &[Effect]) -> Option<&str> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Backend(Command::SaveDraft { room, body }) if room == "dm" => Some(body.as_str()),
        _ => None,
    })
}

#[test]
fn whats_held_is_kept_as_the_draft_until_it_goes() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("Hello".into()));
    assert_eq!(kept(&hold(&mut app)), Some("Hello"));
    let effects = app.dispatch(Action::SetDraft("Next".into()));
    assert_eq!(kept(&effects), Some("Hello\nNext"));
    // Read back meanwhile, it doesn't show in the composer too.
    app.dispatch(Action::SetDraft(String::new()));
    app.apply(Event::Draft {
        room: "dm".into(),
        body: "Hello".into(),
    });
    assert_eq!(app.state.draft(), "");
    app.dispatch(Action::SetDraft("Next".into()));
    let id = app.sendguard_held()[0].id;
    let effects = app.dispatch(Action::Sendguard(SendguardAct::Release {
        id,
        not_before: None,
    }));
    assert_eq!(sends(&effects).len(), 1);
    assert_eq!(kept(&effects), Some("Next"));
}

#[test]
fn undo_puts_the_text_and_the_reply_back() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::SetDraft("Oops".into()));
    hold(&mut app);
    let id = app.sendguard_held()[0].id;
    let effects = app.dispatch(Action::Sendguard(SendguardAct::Undo(id)));
    assert!(sends(&effects).is_empty(), "it never goes");
    assert_eq!(app.state.draft(), "Oops");
    assert!(matches!(
        app.state.compose(),
        Some(Compose::Reply { item, .. }) if item == "e:$bob"
    ));
    assert!(app.sendguard_held().is_empty());
    // Written since, it follows what comes back.
    hold(&mut app);
    let id = app.sendguard_held()[0].id;
    app.dispatch(Action::SetDraft("and more".into()));
    app.dispatch(Action::Sendguard(SendguardAct::Undo(id)));
    assert_eq!(app.state.draft(), "Oops\nand more");
}

/// Files added since the message was held were dropped, unsaid, past the
/// ten a message carries.
#[test]
fn undo_keeps_every_file_and_sending_says_they_are_too_many() {
    let folder = tempfile::tempdir().unwrap();
    let mut files: Vec<std::path::PathBuf> = (0..=chat::MAX_FILES)
        .map(|at| {
            let path = folder.path().join(format!("{at}.txt"));
            std::fs::write(&path, "file").unwrap();
            path
        })
        .collect();
    let added = files.pop().expect("one more than a message carries");
    let mut app = connected();
    app.dispatch(Action::Stage(files));
    hold(&mut app);
    let id = app.sendguard_held()[0].id;
    app.dispatch(Action::Stage(vec![added.clone()]));
    app.dispatch(Action::Sendguard(SendguardAct::Undo(id)));
    assert_eq!(app.state.staged().len(), chat::MAX_FILES + 1);
    assert_eq!(app.state.staged()[chat::MAX_FILES].path, added);
    assert!(sends(&app.dispatch(Action::Send)).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("A message carries up to 10 files.")
    );
    assert_eq!(app.state.staged().len(), chat::MAX_FILES + 1, "all wait on");
    app.dispatch(Action::Unstage(0));
    let effects = app.dispatch(Action::Send);
    let [Command::Send { files, .. }] = sends(&effects)[..] else {
        panic!("it goes");
    };
    assert_eq!(files.len(), chat::MAX_FILES);
}

#[test]
fn what_is_held_goes_before_another_room_shows_and_comes_back_if_refused() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("Bye".into()));
    hold(&mut app);
    let effects = app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    let sent = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Backend(Command::Send { .. })))
        .expect("it goes as the room does");
    let opened = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Backend(Command::Open(_))))
        .expect("the next room opens");
    assert!(sent < opened, "before the next room opens");
    assert!(app.sendguard_held().is_empty());
    // Refused, it's back in its room's composer.
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Bye".into(),
        result: Err("offline"),
    });
    assert_eq!(app.state.draft_in("dm"), "Bye");
    assert_eq!(app.state.notice.as_deref(), Some("offline"));
}

#[test]
fn a_release_waits_its_turn_and_flush_sends_everything() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("One".into()));
    hold(&mut app);
    app.dispatch(Action::SetDraft("Two".into()));
    hold(&mut app);
    let ids: Vec<u64> = app.sendguard_held().iter().map(|held| held.id).collect();
    assert_eq!(ids.len(), 2);
    let release = |app: &mut Application, id| {
        app.dispatch(Action::Sendguard(SendguardAct::Release {
            id,
            not_before: None,
        }))
    };
    assert_eq!(sends(&release(&mut app, ids[0])).len(), 1);
    assert!(
        release(&mut app, ids[1]).is_empty(),
        "one message at a time"
    );
    assert_eq!(app.sendguard_held().len(), 1, "still held");
    let effects = app.dispatch(Action::Sendguard(SendguardAct::Flush));
    assert_eq!(sends(&effects).len(), 1);
    assert!(app.sendguard_held().is_empty());
}

#[test]
fn the_threads_composer_holds_too_and_lets_go_as_the_thread_closes() {
    let mut app = connected();
    app.state.aside = Some(Default::default());
    let aside = app.state.aside.as_mut().expect("the thread beside");
    aside.room = "general".into();
    aside.ready = true;
    app.dispatch(Action::SetDraft("In the channel".into()));
    app.dispatch(Action::SetAsideDraft("In the thread".into()));
    let effects = app.dispatch(Action::Sendguard(SendguardAct::HoldAside(
        SystemTime::now() + Duration::from_secs(5),
    )));
    assert!(sends(&effects).is_empty());
    let [held] = app.sendguard_held() else {
        panic!("one message held");
    };
    assert_eq!(
        (held.room.as_str(), held.text.as_str()),
        ("general", "In the thread")
    );
    assert_eq!(app.state.aside_draft(), "");
    assert_eq!(app.state.draft(), "In the channel", "the channel's stays");
    let effects = app.dispatch(Action::CloseAside);
    let sent = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Backend(Command::Send { room, .. }) if room == "general"))
        .expect("it goes as the thread closes");
    let closed = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Backend(Command::Aside(None))))
        .expect("the thread closes");
    assert!(sent < closed, "before it closes");
    assert!(app.sendguard_held().is_empty());
}

#[test]
fn what_a_thread_holds_goes_before_another_shows_beside() {
    let mut app = connected();
    app.state.aside = Some(Default::default());
    let aside = app.state.aside.as_mut().expect("the thread beside");
    aside.room = "general".into();
    aside.ready = true;
    app.dispatch(Action::SetAsideDraft("In the thread".into()));
    app.dispatch(Action::Sendguard(SendguardAct::HoldAside(
        SystemTime::now() + Duration::from_secs(5),
    )));
    let effects = app.show_aside("games".into());
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Send { room, .. }), .., Effect::Backend(Command::Aside(Some(to)))]
            if room == "general" && to == "games"
    ));
    assert!(app.sendguard_held().is_empty());
}

#[test]
fn nothing_written_holds_nothing() {
    let mut app = connected();
    assert!(hold(&mut app).is_empty());
    assert!(app.sendguard_held().is_empty());
}

#[test]
fn mass_mentions_are_found_outside_code() {
    let mut app = connected();
    app.state.rooms = vec![Arc::new(ChatRoom {
        id: crate::discord::room_id("10", "11"),
        network: Network::Discord,
        capabilities: Network::Discord.capabilities(),
        members: 120,
        online: Some(30),
        ..preview_room("x", "general", false, 3)
    })];
    app.state.discord_online = true;
    let room = app.state.rooms[0].id.clone();
    app.state.selected = Some(room.clone());
    app.state.mention_groups = vec![crate::chat::MentionGroup {
        name: "Mods".into(),
        mention: "<@&77>".into(),
        color: None,
        channel: false,
        voice: false,
    }];
    let found = app.sendguard_mentions(&room, "hey @everyone, look");
    assert!(found.everyone && !found.here);
    assert_eq!(found.notified(), Some(120));
    let found = app.sendguard_mentions(&room, "@here and @Mods");
    assert!(found.here && !found.everyone);
    assert_eq!(found.notified(), Some(30));
    assert_eq!(
        found.roles,
        [MassRole {
            name: "Mods".into(),
            loaded: 0,
            partial: true,
        }],
        "nobody loaded yet"
    );
    // Two of the three members loaded hold it; the room has 120.
    let holder = |id: &str, roles: &[&str]| ChatMember {
        roles: roles.iter().map(|role| (*role).to_owned()).collect(),
        ..member(id, id)
    };
    app.state.members = Some(Ok(Arc::new(vec![
        holder("1", &["77"]),
        holder("2", &["5"]),
    ])));
    app.state.found_members = vec![holder("3", &["77", "5"]), holder("1", &["77"])];
    let found = app.sendguard_mentions(&room, "@Mods");
    assert_eq!((found.roles[0].loaded, found.roles[0].partial), (2, true));
    Arc::make_mut(&mut app.state.rooms[0]).members = 3;
    let found = app.sendguard_mentions(&room, "@Mods");
    assert_eq!((found.roles[0].loaded, found.roles[0].partial), (2, false));
    assert!(
        !app.sendguard_mentions(&room, "write `@everyone` to ping")
            .any()
    );
    assert!(
        app.sendguard_mentions(&room, "it`s time @everyone").any(),
        "a backtick alone starts no code"
    );
    assert!(!app.sendguard_mentions(&room, "nobody at all").any());
    assert!(!app.sendguard_mentions("dm", "@everyone").any());
}
