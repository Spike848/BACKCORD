//! Threads and forums.

use super::*;

#[test]
fn a_deleted_thread_moves_where_the_next_archived_page_starts() {
    let listed = |id: &str| chat::ListedThread {
        room: id.into(),
        archived: true,
        ..Default::default()
    };
    let (mut list, _) = ThreadList::open("discord:10:11".into(), true);
    list.came(None, 0, Ok((vec![listed("40"), listed("41")], true)));
    assert_eq!(list.next, 25);
    list.forget("50");
    assert_eq!(list.next, 25, "it wasn't among those loaded");
    list.forget("40");
    assert_eq!((list.next, list.archived.len()), (24, 1));
    // A page already asked for is still taken when it comes.
    assert_eq!(list.more().len(), 1);
    list.forget("41");
    list.came(None, 24, Ok((vec![listed("42")], false)));
    assert!(!list.loading && list.archived.len() == 1);
}

/// A thread of a loaded page that opened again since isn't among the
/// archived ones Discord counts: the next page starts one earlier, or it
/// would skip one.
#[test]
fn a_thread_opened_again_moves_where_the_next_archived_page_starts() {
    let listed = |id: &str, archived: bool| chat::ListedThread {
        room: id.into(),
        archived,
        ..Default::default()
    };
    let (mut list, _) = ThreadList::open("discord:10:11".into(), true);
    let page = vec![listed("40", true), listed("41", true)];
    list.came(None, 0, Ok((page, true)));
    // One closed since, or never loaded, changes nothing.
    list.reopened(&[listed("41", true), listed("50", false)]);
    assert_eq!((list.next, list.archived.len()), (25, 2));
    list.reopened(&[listed("40", false)]);
    assert_eq!((list.next, list.archived.len()), (24, 1));
    list.reopened(&[listed("40", false)]);
    assert_eq!(list.next, 24, "once");
}

/// A closed thread can't be joined as it is: it opens first, where this
/// account may open it.
#[test]
#[cfg(feature = "discord")]
fn joining_a_closed_thread_opens_it_first() {
    let mut app = discord_server();
    // The thread is open on screen, where this account isn't in it.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.viewing = vec!["30".into()];
    app.apply(discord_event(snapshot));
    let reopens = |app: &mut Application, archived: bool, locked: bool| {
        change_server(app, |server| {
            server.put_thread(&serde_json::json!({
                "id": "30", "type": 11, "name": "Plans", "parent_id": "11",
                "guild_id": "10", "last_message_id": "30",
                "thread_metadata": {"archived": archived, "locked": locked},
            }));
            for channel in &mut server.threads {
                channel.thread.as_mut().unwrap().joined = false;
            }
        });
        let effects = app.dispatch(Action::JoinThread {
            room: "discord:10:30".into(),
            join: true,
            location: "Context Menu",
        });
        match effects.as_slice() {
            [
                Effect::Backend(Command::Discord(DiscordCommand::JoinThread {
                    join: true,
                    reopen,
                    ..
                })),
            ] => *reopen,
            _ => panic!("expected the join command"),
        }
    };
    assert!(!reopens(&mut app, false, false));
    assert!(reopens(&mut app, true, false));
    // Locked too, only a moderator may open it: Discord says why not.
    assert!(!reopens(&mut app, true, true));
    change_server(&mut app, |server| server.owner_id = Some("1".into()));
    assert!(reopens(&mut app, true, true));
}

/// Nobody leaves a closed thread: Discord isn't asked in vain, nor the
/// thread opened again for everyone, and why is said.
#[test]
#[cfg(feature = "discord")]
fn leaving_a_closed_thread_says_why_it_cant() {
    let mut app = discord_server();
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.viewing = vec!["30".into()];
    app.apply(discord_event(snapshot));
    let leave = |app: &mut Application, archived: bool| {
        change_server(app, |server| {
            server.put_thread(&serde_json::json!({
                "id": "30", "type": 11, "name": "Plans", "parent_id": "11",
                "guild_id": "10", "last_message_id": "30",
                "thread_metadata": {"archived": archived, "locked": false},
            }));
            for channel in &mut server.threads {
                channel.thread.as_mut().unwrap().joined = true;
            }
        });
        app.dispatch(Action::JoinThread {
            room: "discord:10:30".into(),
            join: false,
            location: "Context Menu",
        })
    };
    assert_eq!(leave(&mut app, false).len(), 1);
    assert_eq!(app.state.notice, None);
    assert!(leave(&mut app, true).is_empty());
    let said = app.state.notice.as_deref().unwrap();
    assert!(said.starts_with("This thread is closed"), "{said}");
}

/// A search's results go on past Discord's first 25, a page at a time.
#[test]
fn a_search_of_threads_loads_its_further_pages() {
    let listed = |id: &str| chat::ListedThread {
        room: id.into(),
        ..Default::default()
    };
    let (mut list, _) = ThreadList::open("discord:10:11".into(), true);
    let book = || Some("book".to_owned());
    list.search("book".into());
    assert!(!list.wants_more(), "its first page is on its way");
    list.came(book(), 0, Ok((vec![listed("40"), listed("41")], true)));
    let asks = |list: &mut ThreadList, from: u32| {
        assert!(matches!(
            list.more().as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Threads { query: Some(query), offset, .. }))]
                if query == "book" && *offset == from
        ));
    };
    let rooms = |list: &ThreadList| -> Vec<String> {
        let search = list.search.as_ref().unwrap();
        let found = search.found.as_ref().unwrap().as_ref().unwrap();
        found.iter().map(|thread| thread.room.clone()).collect()
    };
    asks(&mut list, 25);
    assert!(list.page_coming() && list.more().is_empty(), "once");
    // Failed, what was found stays, and it can be asked for again.
    list.came(book(), 25, Err("no".into()));
    assert_eq!(list.page_error().map(String::as_str), Some("no"));
    assert_eq!(rooms(&list), ["40", "41"]);
    asks(&mut list, 25);
    list.came(book(), 25, Ok((vec![listed("41"), listed("42")], true)));
    assert_eq!(rooms(&list), ["40", "41", "42"], "each once");
    // One deleted moves where the next page starts.
    list.forget("40");
    asks(&mut list, 49);
    list.stopped();
    assert!(!list.page_coming() && list.wants_more());
    asks(&mut list, 49);
    list.came(book(), 49, Ok((vec![], false)));
    assert!(list.more().is_empty(), "none left");
}

/// A first page of archived threads that failed can be asked for again.
#[test]
fn a_failed_first_page_of_threads_is_asked_for_again() {
    let (mut list, _) = ThreadList::open("discord:10:11".into(), true);
    list.came(None, 0, Err("no".into()));
    assert!(list.error.is_some() && !list.more && list.wants_more());
    assert_eq!(list.more().len(), 1);
    assert!(list.loading && list.error.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn discord_threads_open_once_listed() {
    use backcord_discord::{
        ready::{Channel, Server, Thread},
        service::{Snapshot, Status},
    };
    let snapshot = |threads: &[&str], joined: &[&str], viewing: Option<&str>| Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            threads: threads
                .iter()
                .map(|id| Channel {
                    id: (*id).into(),
                    name: "Plans".into(),
                    parent: Some("21".into()),
                    thread: Some(Box::new(Thread {
                        joined: joined.contains(id),
                        ..Default::default()
                    })),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })],
        viewing: viewing.into_iter().map(Into::into).collect(),
        ..Default::default()
    };
    let mut app = connected();
    app.apply(discord_event(snapshot(&[], &[], None)));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    // A thread this account isn't in isn't listed: BACKCORD asks for it.
    let effects = app.dispatch(Action::Open("discord:10:30".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::OpenThread { room, beside: false }))]
            if room == "discord:10:30"
    ));
    app.apply(Event::ThreadOpened {
        room: "discord:10:30".into(),
        result: Ok(()),
    });
    let effects = app.apply(discord_event(snapshot(&["30"], &[], Some("30"))));
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:30"));
    assert!(effects.iter().any(
        |effect| matches!(effect, Effect::Backend(Command::Open(id)) if id == "discord:10:30")
    ));
    let thread = app.state.selected_room().unwrap();
    assert_eq!(thread.parent.as_deref(), Some("discord:10:21"));
    // Its menu has no channel's notifications, invites or managing, and
    // joins it.
    let choices = app.menu_choices("discord:10:30");
    assert_eq!(
        choices,
        [
            MenuChoice::JoinThread,
            MenuChoice::CopyLink,
            MenuChoice::CopyId
        ]
    );
    let join = |join| Action::JoinThread {
        room: "discord:10:30".into(),
        join,
        location: "Context Menu",
    };
    assert!(matches!(
        app.dispatch(join(true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::JoinThread {
            room,
            join: true,
            reopen: false,
            location: "Context Menu",
        }))] if room == "discord:10:30"
    ));
    // Its header's More menu offers the same, less marking it read.
    assert_eq!(
        app.thread_more_choices("discord:10:30"),
        [
            MenuChoice::JoinThread,
            MenuChoice::CopyLink,
            MenuChoice::CopyId
        ]
    );
    assert!(app.dispatch(join(false)).is_empty(), "it isn't in it");

    // One Discord won't give says why, and doesn't open later.
    app.dispatch(Action::Open("discord:10:31".into()));
    app.apply(Event::ThreadOpened {
        room: "discord:10:31".into(),
        result: Err("Couldn't open the thread: Missing Access".into()),
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't open the thread: Missing Access")
    );
    app.apply(discord_event(snapshot(&["30", "31"], &["31"], Some("30"))));
    assert!(
        app.state
            .rooms
            .iter()
            .any(|room| room.id == "discord:10:31")
    );
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:30"));
    // One it's in, it leaves.
    let choices = app.menu_choices("discord:10:31");
    assert!(choices.contains(&MenuChoice::LeaveThread));
    assert!(!choices.contains(&MenuChoice::JoinThread));
}

#[test]
#[cfg(feature = "discord")]
fn a_joined_threads_menu_changes_its_own_notifications() {
    use crate::chat::{Muting, NotificationChange, NotifyLevel};
    use backcord_discord::{
        notifications::{Level, Mute},
        ready::{Channel, Server, Thread},
        service::{Snapshot, Status},
    };
    let snapshot = |joined: bool, level: Option<Level>, muted: bool| Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            threads: vec![Channel {
                id: "30".into(),
                name: "Plans".into(),
                parent: Some("21".into()),
                thread: Some(Box::new(Thread {
                    joined,
                    level,
                    mute: Mute { muted, until: None },
                    ..Default::default()
                })),
                ..Default::default()
            }],
            default_level: Level::Mentions,
            ..Default::default()
        })],
        viewing: vec!["30".into()],
        user_id: Some("1".into()),
        ..Default::default()
    };
    let mut app = connected();
    app.apply(discord_event(snapshot(true, None, false)));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:30".into()));
    // Joined, its menu mutes it and chooses its level after leaving it.
    assert_eq!(
        app.menu_choices("discord:10:30"),
        [
            MenuChoice::LeaveThread,
            MenuChoice::ChannelMute,
            MenuChoice::ChannelNotifications,
            MenuChoice::CopyLink,
            MenuChoice::CopyId
        ]
    );
    // Without a level of its own, it notifies as its channel does.
    let own = app.notifications("discord:10:30").unwrap();
    assert_eq!(
        (own.level, own.inherited, own.muted),
        (None, NotifyLevel::Mentions, false)
    );
    let change = |change| Action::ChangeNotifications {
        place: "discord:10:30".into(),
        change,
    };
    let nothing = NotificationChange::Level(Some(NotifyLevel::Nothing));
    assert!(matches!(
        app.dispatch(change(nothing)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ThreadNotifications {
            room,
            change: NotificationChange::Level(Some(NotifyLevel::Nothing)),
        }))] if room == "discord:10:30"
    ));
    let mute = NotificationChange::Mute(Muting::Minutes(15));
    assert!(matches!(
        app.dispatch(change(mute)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ThreadNotifications { .. }
        ))]
    ));
    // A thread has no default to follow, nor a server's switches.
    assert!(
        app.dispatch(change(NotificationChange::Level(None)))
            .is_empty()
    );
    assert!(
        app.dispatch(change(NotificationChange::SuppressRoles(true)))
            .is_empty()
    );
    // Discord's THREAD_MEMBER_UPDATE shows in the menu.
    app.apply(discord_event(snapshot(true, Some(Level::Nothing), true)));
    let own = app.notifications("discord:10:30").unwrap();
    assert_eq!((own.level, own.muted), (Some(NotifyLevel::Nothing), true));
    // Not in it, it has none to change.
    app.apply(discord_event(snapshot(false, None, false)));
    let choices = app.menu_choices("discord:10:30");
    assert!(!choices.contains(&MenuChoice::ChannelNotifications));
    assert!(app.dispatch(change(nothing)).is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn discord_threads_show_beside_their_channel() {
    use backcord_discord::{
        ready::{Channel, Server, Thread},
        service::{Snapshot, Status},
    };
    let snapshot = |threads: &[&str], viewing: &[&str]| Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![
                Channel {
                    id: "21".into(),
                    name: "general".into(),
                    ..Default::default()
                },
                Channel {
                    id: "22".into(),
                    name: "news".into(),
                    ..Default::default()
                },
            ],
            threads: threads
                .iter()
                .map(|id| Channel {
                    id: (*id).into(),
                    name: "Plans".into(),
                    parent: Some("21".into()),
                    thread: Some(Box::new(Thread {
                        joined: *id == "30",
                        ..Default::default()
                    })),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })],
        viewing: viewing.iter().map(|id| (*id).into()).collect(),
        ..Default::default()
    };
    let mut app = connected();
    app.apply(discord_event(snapshot(&["30"], &[])));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    let effects = app.dispatch(Action::OpenAside("discord:10:30".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Aside(Some(room)))] if room == "discord:10:30"
    ));
    // Refused, it says so instead of loading for ever, and asks again.
    app.apply(Event::HistoryLoaded {
        room: "discord:10:30".into(),
        direction: chat::Direction::Latest,
        history: chat::History::Failed,
    });
    assert!(app.state.aside.as_ref().unwrap().history_failed);
    assert!(matches!(
        app.dispatch(Action::AsideEarlier).as_slice(),
        [Effect::Backend(Command::Aside(Some(room)))] if room == "discord:10:30"
    ));
    assert!(!app.state.aside.as_ref().unwrap().history_failed);
    assert!(app.dispatch(Action::AsideEarlier).is_empty(), "once");
    app.apply(Event::Timeline {
        room: "discord:10:30".into(),
        messages: timeline(vec![ChatMessage {
            item: "d:5".into(),
            body: "Saturday?".into(),
            attachments: vec![chat::Attachment {
                name: "map.png".into(),
                size: None,
                image: true,
                dimensions: None,
                preview: None,
                preview_failed: false,
                placeholder: None,
                shown_size: None,
                placement: chat::Placement::Message,
                gif: None,
                spoiler: false,
                video: false,
                url: None,
                description: None,
                ..Default::default()
            }],
            can_react: true,
            can_reply: true,
            ..Default::default()
        }]),
    });
    let aside = app.state.aside.as_ref().unwrap();
    assert!(aside.ready && aside.messages.len() == 1);
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:21"));

    // Its images open from the thread, and show once they come from there.
    let effects = app.dispatch(Action::ViewImage {
        item: "d:5".into(),
        index: 0,
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::ViewImage { room, .. })] if room == "discord:10:30"
    ));
    app.apply(Event::Image {
        room: "discord:10:30".into(),
        item: "d:5".into(),
        index: 0,
        picture: Err("gone"),
    });
    assert_eq!(
        app.state.viewer.as_ref().unwrap().pictures[&0],
        Some(Err("gone"))
    );
    app.dispatch(Action::CloseImage);

    // Its messages act in the thread, and its composer writes there.
    let effects = app.dispatch(Action::React {
        item: "d:5".into(),
        key: "👍".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::React { room, .. })] if room == "discord:10:30"
    ));
    app.dispatch(Action::Reply("d:5".into()));
    assert!(matches!(
        app.state.compose.get("discord:10:30"),
        Some(Compose::Reply { item, .. }) if item == "d:5"
    ));
    assert!(
        app.state.compose().is_none(),
        "the channel's composer stays"
    );
    app.dispatch(Action::SetAsideDraft("Yes".into()));
    let effects = app.dispatch(Action::SendAside);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Send { room, body, reply: Some(reply), .. }), ..]
            if room == "discord:10:30" && body == "Yes" && reply == "d:5"
    ));
    app.apply(Event::SendResult {
        room: "discord:10:30".into(),
        body: "Yes".into(),
        result: Ok(()),
    });

    // Files go with its next message, not the channel's.
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"png").unwrap();
        path
    };
    let (picture, notes) = (file("map.png"), file("notes.txt"));
    assert!(app.state.aside_can_attach());
    app.dispatch(Action::StageAside(vec![picture.clone(), notes]));
    assert!(
        app.state.staged().is_empty(),
        "the channel's composer stays"
    );
    assert_eq!(app.state.aside_staged().len(), 2);
    app.dispatch(Action::ToggleAsideSpoiler(0));
    app.dispatch(Action::UnstageAside(1));
    assert!(app.state.can_send_in("discord:10:30"), "files alone send");
    let effects = app.dispatch(Action::SendAside);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Send { room, files, .. })]
            if room == "discord:10:30"
                && matches!(files.as_slice(), [chat::OutgoingFile { path, spoiler: true, .. }] if *path == picture)
    ));
    app.apply(Event::SendResult {
        room: "discord:10:30".into(),
        body: String::new(),
        result: Ok(()),
    });
    assert!(app.state.aside_staged().is_empty(), "sent with the message");
    // Those made smaller for it first wait there with no notice, as it's
    // on screen.
    app.state.notice = None;
    app.dispatch(Action::StageIn {
        room: "discord:10:30".into(),
        paths: vec![picture],
    });
    assert_eq!(app.state.aside_staged().len(), 1);
    assert_eq!(app.state.notice, None);
    app.dispatch(Action::UnstageAside(0));

    // Expanding it shows it in place of its channel.
    let effects = app.dispatch(Action::ExpandAside);
    assert!(app.state.aside.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:30"));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Aside(None)), .., Effect::Backend(Command::Open(room))]
            if room == "discord:10:30"
    ));

    // One that isn't listed shows once Discord gives it, and goes with
    // its channel.
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    let effects = app.dispatch(Action::OpenAside("discord:10:31".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::OpenThread { room, beside: true }))]
            if room == "discord:10:31"
    ));
    let effects = app.apply(discord_event(snapshot(&["30", "31"], &["21", "31"])));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Aside(Some(room))) if room == "discord:10:31"
    )));
    let effects = app.dispatch(Action::SelectRoom("discord:10:22".into()));
    assert!(matches!(
        effects.first(),
        Some(Effect::Backend(Command::Aside(None)))
    ));
    assert!(app.state.aside.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_channels_threads_list_as_discords_client_lists_them() {
    use backcord_discord::{
        ready::{self, Access, permission},
        service::{Snapshot, Status},
    };
    use chat::ListedThread;
    let bits = |bits: u64| bits.to_string();
    let thread = |id: &str, name: &str, parent: &str, last: &str, archived: bool, joined: bool| {
        let mut thread = serde_json::json!({
            "id": id, "type": 11, "name": name, "parent_id": parent, "guild_id": "10",
            "last_message_id": last, "member_count": 3, "member_ids_preview": ["2", "3"],
            "thread_metadata": {"archived": archived, "locked": false},
        });
        if joined {
            thread["member"] = serde_json::json!({"id": id, "user_id": "1", "flags": 1});
        }
        thread
    };
    let mut server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "99", "properties": {"name": "Test"},
        "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": bits(
            permission::VIEW_CHANNEL | permission::SEND_MESSAGES
                | permission::READ_MESSAGE_HISTORY | permission::SEND_MESSAGES_IN_THREADS)}],
        "channels": [
            {"id": "11", "type": 0, "name": "general", "position": 0},
            {"id": "12", "type": 5, "name": "news", "position": 1,
             "permission_overwrites": [{"id": "10", "type": 0, "allow": "0",
                                        "deny": bits(permission::READ_MESSAGE_HISTORY)}]},
            {"id": "13", "type": 2, "name": "Lounge", "position": 2},
        ],
        "threads": [
            thread("30", "Plans", "11", "300", false, true),
            thread("31", "Book club", "11", "310", false, false),
            thread("32", "Old", "11", "200", true, false),
            thread("33", "Secret", "11", "320", false, false),
            thread("34", "Elsewhere", "12", "330", false, false),
        ],
    }))
    .unwrap();
    // READY lists only those she's in; the rest came with THREAD_LIST_SYNC.
    // As the service publishes them, a private one she isn't in is hidden.
    for channel in &mut server.threads {
        channel.thread.as_mut().unwrap().joined = channel.id == "30";
    }
    let server = marked(
        server,
        &[(
            "33",
            ChannelMarks {
                access: Access::Hidden,
                ..Default::default()
            },
        )],
    );
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![server],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let general = "discord:10:11".to_owned();
    app.dispatch(Action::SelectRoom(general.clone()));
    assert_eq!(app.state.threads_channel(), Some(general.as_str()));

    // Opening it asks for the first page of archived threads, and only that.
    assert!(matches!(
        app.dispatch(Action::ShowThreads(true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Threads { room, query: None, offset: 0 }))]
            if *room == general
    ));
    let rooms = |threads: &[ListedThread]| {
        threads
            .iter()
            .map(|thread| {
                thread
                    .room
                    .as_str()
                    .trim_start_matches("discord:10:")
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    let listed = |id: &str, last: u64| ListedThread {
        room: format!("discord:10:{id}"),
        name: format!("Thread {id}"),
        archived: true,
        last,
        ..Default::default()
    };
    // Until the first page answers, the active ones show, and none of the
    // archived ones the server knows.
    let sections = app.thread_sections().unwrap();
    assert_eq!(rooms(&sections.joined), ["30"]);
    assert!(sections.older.is_empty());
    app.apply(Event::Threads {
        room: general.clone(),
        query: None,
        offset: 0,
        result: Ok((vec![listed("40", 250), listed("41", 150)], true)),
        starters: vec![],
    });
    let sections = app.thread_sections().unwrap();
    assert_eq!(rooms(&sections.joined), ["30"]);
    assert_eq!(rooms(&sections.other), ["31"], "the hidden one stays out");
    // Those the server knows were archived join the pages they fall within.
    assert_eq!(rooms(&sections.older), ["40", "32", "41"]);
    let plans = &sections.joined[0];
    assert_eq!((plans.last, plans.members), (300, 3));
    assert_eq!(plans.member_avatars.len(), 2);

    // The next page loads once, from where the last ended.
    assert!(matches!(
        app.dispatch(Action::MoreThreads).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Threads {
            query: None,
            offset: 25,
            ..
        }))]
    ));
    assert!(app.dispatch(Action::MoreThreads).is_empty());
    app.apply(Event::Threads {
        room: general.clone(),
        query: None,
        offset: 25,
        result: Ok((vec![listed("42", 100)], false)),
        starters: vec![],
    });
    assert_eq!(
        rooms(&app.thread_sections().unwrap().older),
        ["40", "32", "41", "42"]
    );
    assert!(app.dispatch(Action::MoreThreads).is_empty(), "none left");

    // One deleted meanwhile goes, though the server never listed it.
    app.apply(Event::ThreadDeleted {
        room: "discord:10:42".into(),
    });
    assert_eq!(
        rooms(&app.thread_sections().unwrap().older),
        ["40", "32", "41"]
    );

    // A search stands in for the list until it's cleared.
    assert!(matches!(
        app.dispatch(Action::SearchThreads(" book ".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Threads { query: Some(query), offset: 0, .. }))]
            if query == "book"
    ));
    app.apply(Event::Threads {
        room: general.clone(),
        query: Some("book".into()),
        offset: 0,
        result: Ok((vec![listed("31", 310)], false)),
        starters: vec![],
    });
    let search = app.state.thread_list().unwrap().search.as_ref().unwrap();
    assert!(matches!(&search.found, Some(Ok(found)) if found.len() == 1));
    // One renamed elsewhere reads so among what was found.
    change_server(&mut app, |server| {
        server.put_thread(&thread("31", "Film club", "11", "310", true, false));
    });
    let search = app.state.thread_list().unwrap().search.as_ref().unwrap();
    assert!(matches!(&search.found, Some(Ok(found))
        if found.len() == 1 && found[0].name == "Film club" && found[0].archived));
    app.apply(Event::ThreadDeleted {
        room: "discord:10:31".into(),
    });
    let search = app.state.thread_list().unwrap().search.as_ref().unwrap();
    assert!(matches!(&search.found, Some(Ok(found)) if found.is_empty()));
    assert!(
        app.dispatch(Action::SearchThreads(String::new()))
            .is_empty()
    );
    assert!(app.state.thread_list().unwrap().search.is_none());

    // Closing it, or opening another room, forgets what it found.
    assert!(matches!(
        app.dispatch(Action::ShowThreads(false)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::CloseThreads
        ))]
    ));
    assert!(app.state.threads.is_none());
    app.dispatch(Action::ShowThreads(true));
    let effects = app.dispatch(Action::SelectRoom("discord:10:30".into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::CloseThreads))
    )));
    assert!(app.state.threads.is_none());
    // A thread lists its channel's threads.
    assert_eq!(app.state.threads_channel(), Some(general.as_str()));

    // Without its history, a channel lists only its active threads, as
    // Discord's client does.
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert!(app.dispatch(Action::ShowThreads(true)).is_empty());
    let sections = app.thread_sections().unwrap();
    assert_eq!(rooms(&sections.other), ["34"]);
    // A voice channel has none.
    app.dispatch(Action::Open("discord:10:13".into()));
    assert_eq!(app.state.threads_channel(), None);
}

/// A reply that continues a long chain of replies suggests a thread from
/// the message replied to, as Discord's composer does; a short chain, or a
/// channel no thread can start in, doesn't.
#[test]
#[cfg(feature = "discord")]
fn a_long_chain_of_replies_suggests_a_thread() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let threads = permission::CREATE_PUBLIC_THREADS;
    let server = |allowed: u64| {
        let server = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": (
                permission::VIEW_CHANNEL | permission::SEND_MESSAGES
                    | permission::READ_MESSAGE_HISTORY | allowed).to_string()}],
            "channels": [{"id": "11", "type": 0, "name": "general", "position": 0}],
        }))
        .unwrap();
        Event::Discord(Arc::new(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            servers: vec![MarkedServer::from(server)],
            ..Default::default()
        }))
    };
    let mut app = Application::default();
    app.apply(server(threads));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let general = "discord:10:11".to_owned();
    app.dispatch(Action::SelectRoom(general.clone()));
    // d:2 answers d:1, d:3 answers d:2, d:4 answers d:3.
    let answering = |item: &str, to: Option<&str>| ChatMessage {
        reply: to.map(|to| chat::Reply {
            item: Some(to.into()),
            ..Default::default()
        }),
        ..message(item, false)
    };
    app.apply(Event::Timeline {
        room: general,
        messages: timeline(vec![
            answering("d:1", None),
            answering("d:2", Some("d:1")),
            answering("d:3", Some("d:2")),
            answering("d:4", Some("d:3")),
        ]),
    });
    app.dispatch(Action::Reply("d:2".into()));
    assert_eq!(app.thread_suggestion(), None, "two replies with this one");
    app.dispatch(Action::Reply("d:4".into()));
    assert_eq!(app.thread_suggestion(), Some(("d:4", 4)));
    // Where no thread can start, no suggestion.
    app.apply(server(0));
    assert_eq!(app.thread_suggestion(), None);
}

#[test]
#[cfg(feature = "discord")]
fn a_thread_starts_from_discords_new_thread_form() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let bits = |bits: u64| bits.to_string();
    let server = |threads: Vec<serde_json::Value>| {
        let mut server = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": bits(
                permission::VIEW_CHANNEL | permission::SEND_MESSAGES
                    | permission::READ_MESSAGE_HISTORY | permission::SEND_MESSAGES_IN_THREADS
                    | permission::CREATE_PUBLIC_THREADS | permission::CREATE_PRIVATE_THREADS)}],
            "channels": [
                {"id": "11", "type": 0, "name": "general", "position": 0},
                {"id": "12", "type": 5, "name": "news", "position": 1},
                {"id": "14", "type": 0, "name": "quiet", "position": 2,
                 "permission_overwrites": [{"id": "10", "type": 0, "allow": "0",
                                            "deny": bits(permission::CREATE_PUBLIC_THREADS)}]},
            ],
            "threads": threads,
        }))
        .unwrap();
        for channel in &mut server.threads {
            channel.thread.as_mut().unwrap().joined = true;
        }
        Event::Discord(Arc::new(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            servers: vec![MarkedServer::from(server)],
            ..Default::default()
        }))
    };
    let mut app = Application::default();
    app.apply(server(vec![]));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let general = "discord:10:11".to_owned();
    app.dispatch(Action::SelectRoom(general.clone()));
    app.apply(Event::Timeline {
        room: general.clone(),
        messages: timeline(vec![ChatMessage {
            body: "## Plan for the weekend trip to the mountains with everyone\nDetails".into(),
            ..message("d:500", false)
        }]),
    });
    assert!(app.can_start_threads());
    assert_eq!(app.thread_starts(&general), (true, true));

    // From a message: public, named after it unless named, and the
    // channel's draft becomes its first message.
    app.dispatch(Action::SetDraft("Who's driving?".into()));
    let effects = app.dispatch(Action::NewThread {
        message: Some("d:500".into()),
        from: ThreadFrom::Message,
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::SaveDraft { room, body }) if *room == general && body.is_empty()
    )));
    let form = app.state.new_thread().unwrap();
    assert_eq!(form.default_name, "Plan for the weekend trip to the...");
    assert_eq!(form.body, "Who's driving?");
    assert!(!form.can_private);
    assert_eq!(app.state.draft(), "");
    assert!(matches!(
        app.dispatch(Action::CreateThread).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::StartThread {
            room, message: Some(message), name, private: false, location: "Message",
        }))] if *room == general && message == "d:500" && name == "Plan for the weekend trip to the..."
    ));
    // Discord tells of the thread before it answers; it opens beside the
    // channel, and its first message goes once its timeline comes.
    app.apply(server(vec![serde_json::json!({
        "id": "500", "type": 11, "name": "Plan for the weekend trip to the...",
        "parent_id": "11", "guild_id": "10", "member_count": 1,
        "thread_metadata": {"archived": false, "locked": false},
    })]));
    let thread = "discord:10:500".to_owned();
    assert!(
        app.apply(Event::ThreadStarted {
            room: general.clone(),
            result: Ok(thread.clone()),
        })
        .iter()
        .any(|effect| matches!(effect, Effect::Backend(Command::Aside(Some(room))) if *room == thread))
    );
    assert!(app.state.new_thread.is_none());
    let effects = app.apply(Event::Timeline {
        room: thread.clone(),
        messages: timeline(vec![]),
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Send { room, body, .. }) if *room == thread && body == "Who's driving?"
    )));

    // From the composer's menu: it needs a name and a first message, and
    // may be private.
    app.dispatch(Action::CloseAside);
    app.dispatch(Action::NewThread {
        message: None,
        from: ThreadFrom::PlusButton,
    });
    let form = app.state.new_thread().unwrap();
    assert!(form.can_private && !form.only_private && !form.private);
    app.dispatch(Action::CreateThread);
    assert_eq!(
        app.state.new_thread().unwrap().error.as_deref(),
        Some("Thread Name is required")
    );
    app.dispatch(Action::WriteNewThread {
        name: Some(format!("Snacks\n{}", "a".repeat(150))),
        body: None,
    });
    let form = app.state.new_thread().unwrap();
    assert_eq!(form.error, None);
    assert_eq!(form.name.chars().count(), THREAD_NAME_LIMIT);
    assert!(form.name.starts_with("Snacks a"));
    app.dispatch(Action::CreateThread);
    assert_eq!(
        app.state.new_thread().unwrap().error.as_deref(),
        Some("Starter Message is required")
    );
    app.dispatch(Action::SetThreadPrivate(true));
    app.dispatch(Action::WriteNewThread {
        name: Some("Snacks".into()),
        body: Some("Chips?".into()),
    });
    assert!(matches!(
        app.dispatch(Action::CreateThread).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StartThread {
                message: None,
                private: true,
                location: "Plus Button",
                ..
            }
        ))]
    ));
    // A refusal leaves the form as it was, saying why.
    app.apply(Event::ThreadStarted {
        room: general,
        result: Err("Couldn't start the thread: no".into()),
    });
    let form = app.state.new_thread().unwrap();
    assert!(!form.starting);
    assert_eq!(form.error.as_deref(), Some("Couldn't start the thread: no"));
    // Closing what was written asks first.
    app.dispatch(Action::CloseNewThread);
    assert!(app.state.new_thread().unwrap().leaving);
    app.dispatch(Action::StayInNewThread);
    assert!(!app.state.new_thread().unwrap().leaving);
    // Opened again, it keeps what was written, the draft after it.
    app.dispatch(Action::SetDraft("Dips too".into()));
    app.dispatch(Action::NewThread {
        message: None,
        from: ThreadFrom::PlusButton,
    });
    assert_eq!(app.state.new_thread().unwrap().body, "Chips?\nDips too");
    app.dispatch(Action::CloseNewThread);
    app.dispatch(Action::LeaveNewThread);
    assert!(app.state.new_thread.is_none());

    // Opened again from a message, it keeps the name written. Another
    // channel's gives this one's text back to its composer.
    let plus = || Action::NewThread {
        message: None,
        from: ThreadFrom::PlusButton,
    };
    app.dispatch(plus());
    app.dispatch(Action::WriteNewThread {
        name: Some("Snacks".into()),
        body: Some("Chips?".into()),
    });
    app.dispatch(Action::NewThread {
        message: Some("d:500".into()),
        from: ThreadFrom::Message,
    });
    assert_eq!(app.state.new_thread().unwrap().name, "Snacks");
    app.dispatch(Action::CreateThread);
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    app.state.new_thread.as_mut().expect("on its way").starting = false;
    app.dispatch(plus());
    assert_eq!(app.state.drafts["discord:10:11"], "Chips?");
    app.state.new_thread = None;

    // An announcement channel has no private threads; where only private
    // ones may start, the form starts one, and messages offer none.
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    app.dispatch(Action::NewThread {
        message: None,
        from: ThreadFrom::PlusButton,
    });
    assert!(!app.state.new_thread().unwrap().can_private);
    app.dispatch(Action::SelectRoom("discord:10:14".into()));
    assert!(app.state.new_thread.is_none(), "another room closes it");
    assert!(!app.can_start_threads());
    app.dispatch(Action::NewThread {
        message: None,
        from: ThreadFrom::PlusButton,
    });
    let form = app.state.new_thread().unwrap();
    assert!(form.only_private && form.private);
    app.dispatch(Action::SetThreadPrivate(false));
    assert!(app.state.new_thread().unwrap().private);
}

#[test]
fn a_threads_default_name_is_discords() {
    let named = |body: &str| {
        default_thread_name(&ChatMessage {
            body: body.into(),
            ..Default::default()
        })
    };
    assert_eq!(named("- # Short\nmore"), "Short");
    assert_eq!(named(""), "Thread");
    assert_eq!(named(&"x".repeat(50)), format!("{}...", "x".repeat(40)));
}

#[test]
#[cfg(feature = "discord")]
fn a_forum_shows_its_posts_as_discords_client_does() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    use chat::{ListedThread, PostStarter};
    let bits = |bits: u64| bits.to_string();
    let post = |id: &str, name: &str, last: &str, flags: u64, tags: &[&str]| {
        serde_json::json!({
            "id": id, "type": 11, "name": name, "parent_id": "15", "guild_id": "10",
            "last_message_id": last, "flags": flags, "applied_tags": tags, "message_count": 2,
            "thread_metadata": {"archived": false, "locked": false},
        })
    };
    let snapshot = |posts: &[serde_json::Value]| {
        let mut server = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": bits(
                permission::VIEW_CHANNEL | permission::SEND_MESSAGES
                    | permission::READ_MESSAGE_HISTORY | permission::SEND_MESSAGES_IN_THREADS)}],
            "channels": [
                {"id": "11", "type": 0, "name": "general", "position": 0},
                {"id": "15", "type": 15, "name": "ideas", "position": 1,
                 "available_tags": [
                     {"id": "7", "name": "Bug", "emoji_id": null, "emoji_name": "🐛"},
                     {"id": "8", "name": "Idea", "emoji_id": "9", "emoji_name": "idea"},
                 ],
                 "default_reaction_emoji": {"emoji_id": null, "emoji_name": "👍"}},
            ],
            "threads": posts,
        }))
        .unwrap();
        // Read up to the joined post, which she opened; the newest she never
        // opened.
        for channel in &mut server.threads {
            if let Some(thread) = channel.thread.as_deref_mut() {
                thread.joined = channel.id == "45";
            }
        }
        let server = MarkedServer::marked(server, ServerMarks::default(), |channel| ChannelMarks {
            last_read: 45,
            opened: channel.thread.is_some() && channel.id == "45",
            ..Default::default()
        });
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            servers: vec![server],
            ..Default::default()
        })
    };
    let posts = vec![
        post("40", "Welcome", "41", 2, &[]),
        post("45", "Joined", "60", 0, &["7"]),
        post("50", "Newest", "50", 0, &["8", "7"]),
    ];
    let mut app = Application::default();
    app.apply(snapshot(&posts));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let ideas = "discord:10:15".to_owned();
    let room = |id: &str| format!("discord:10:{id}");
    assert!(
        app.state
            .rooms
            .iter()
            .any(|listed| listed.id == ideas && listed.forum)
    );

    // Opening it shows its posts in place of messages: it asks for older
    // ones and for the first messages of the cards on top, pinned first.
    let effects = app.dispatch(Action::SelectRoom(ideas.clone()));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Open(_))))
    );
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::ViewForum { room })) if *room == ideas
    )));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Threads { room, query: None, offset: 0 }))
            if *room == ideas
    )));
    let asked: Vec<_> = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Posts { posts, .. })) => {
                Some(posts.clone())
            }
            _ => None,
        })
        .expect("first messages asked for");
    assert_eq!(asked, [room("40"), room("45"), room("50")]);
    assert!(app.state.room_ready);
    // A forum has no list of threads, pins or member list.
    assert_eq!(app.state.threads_channel(), None);
    assert!(!app.state.lists_members());

    let shown = app.forum_posts().unwrap();
    let names: Vec<_> = shown
        .active
        .iter()
        .map(|post| post.thread.name.as_str())
        .collect();
    assert_eq!(names, ["Welcome", "Joined", "Newest"]);
    let news: Vec<_> = shown.active.iter().map(|post| post.new).collect();
    assert_eq!(news, [false, false, true], "only one made since, unopened");
    let tags: Vec<_> = shown.active[2]
        .tags
        .iter()
        .map(|tag| tag.name.as_str())
        .collect();
    assert_eq!(tags, ["Bug", "Idea"], "in the forum's order");
    assert!(shown.active[0].thread.pinned);

    // Their first messages come; one Discord didn't answer for was deleted,
    // and nothing more is asked for.
    let starter = |text: &str| PostStarter {
        text: text.into(),
        ..Default::default()
    };
    let effects = app.apply(Event::Posts {
        room: ideas.clone(),
        posts: asked,
        result: Ok(vec![
            (room("40"), Some(starter("Hello"))),
            (room("45"), Some(starter("Idea"))),
        ]),
    });
    assert!(effects.is_empty());
    let shown = app.forum_posts().unwrap();
    assert_eq!(shown.active[0].starter, Some(Some(starter("Hello"))));
    assert_eq!(shown.active[2].starter, Some(None));

    // Older posts come with their own first messages.
    app.apply(Event::Threads {
        room: ideas.clone(),
        query: None,
        offset: 0,
        result: Ok((
            vec![ListedThread {
                room: room("30"),
                name: "Old".into(),
                archived: true,
                last: 30,
                ..Default::default()
            }],
            true,
        )),
        starters: vec![(room("30"), Some(starter("Long ago")))],
    });
    let shown = app.forum_posts().unwrap();
    assert_eq!(shown.older.len(), 1);
    assert_eq!(shown.older[0].starter, Some(Some(starter("Long ago"))));
    // Scrolled near the end, the next page of older posts loads.
    assert!(
        app.dispatch(Action::MorePosts)
            .iter()
            .any(|effect| matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::Threads { offset: 25, .. }))
            ))
    );

    // A post made while it shows wants its first message.
    let mut more = posts;
    more.push(post("55", "Brand new", "55", 0, &[]));
    let effects = app.apply(snapshot(&more));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Posts { posts, .. })) if *posts == [room("55")]
    )));
    // It failed to come: Show more asks for it again, however short the list.
    app.apply(Event::Posts {
        room: ideas,
        posts: vec![room("55")],
        result: Err("busy".into()),
    });
    assert!(app.state.forum().unwrap().wants_more(0));
    let effects = app.dispatch(Action::MorePosts);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Posts { posts, .. })) if *posts == [room("55")]
    )));

    // Another room forgets it all.
    let effects = app.dispatch(Action::SelectRoom(room("11")));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::CloseThreads))
    )));
    assert!(app.state.forum.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_forum_opened_again_takes_no_answer_of_its_earlier_visit() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let threads: Vec<_> = (40..55)
        .map(|id| {
            serde_json::json!({
                "id": id.to_string(), "type": 11, "name": format!("Post {id}"),
                "parent_id": "15", "guild_id": "10", "last_message_id": id.to_string(),
                "thread_metadata": {"archived": false, "locked": false},
            })
        })
        .collect();
    let server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "99", "properties": {"name": "Test"},
        "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions":
            (permission::VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY).to_string()}],
        "channels": [
            {"id": "11", "type": 0, "name": "general", "position": 0},
            {"id": "15", "type": 15, "name": "ideas", "position": 1},
        ],
        "threads": threads,
    }))
    .unwrap();
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::marked(server, ServerMarks::default(), |_| {
            ChannelMarks::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let ideas = "discord:10:15".to_owned();
    let asked = |effects: &[Effect]| -> Vec<Vec<String>> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Posts { posts, .. })) => {
                    Some(posts.clone())
                }
                _ => None,
            })
            .collect()
    };
    let answer = |posts: &[String]| Event::Posts {
        room: ideas.clone(),
        posts: posts.to_vec(),
        result: Ok(posts
            .iter()
            .map(|post| (post.clone(), Some(chat::PostStarter::default())))
            .collect()),
    };
    // The cards of the first page are asked for together, ten to a request.
    let both = asked(&app.dispatch(Action::SelectRoom(ideas.clone())));
    let [first, next] = both.as_slice() else {
        panic!("{both:?}");
    };
    assert_eq!((first.len(), next.len()), (10, 5));

    // Left and opened again, with others active, before any came: they're
    // asked for anew, and a late answer to another ask calls none deleted.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let again = asked(&app.dispatch(Action::SelectRoom(ideas.clone())));
    assert_eq!(again, both);
    app.apply(answer(&first[..4]));
    let shown = app.forum_posts().unwrap();
    assert!(shown.active.iter().all(|post| post.starter.is_none()));
    // Nor does its failure stop this visit's asking.
    app.apply(Event::Posts {
        room: ideas.clone(),
        posts: first[..4].to_vec(),
        result: Err("busy".into()),
    });
    assert!(
        asked(&app.apply(answer(first))).is_empty(),
        "both were asked"
    );
    app.apply(answer(next));
    let starters = |app: &Application| {
        let shown = app.forum_posts().unwrap();
        let known = shown.active.iter();
        known
            .filter(|post| matches!(post.starter, Some(Some(_))))
            .count()
    };
    assert_eq!(starters(&app), 15);

    // Opened again, its cards show at once and are asked for all the same;
    // one Discord has no more says so.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert_eq!(
        asked(&app.dispatch(Action::SelectRoom(ideas.clone()))),
        both
    );
    assert_eq!(starters(&app), 15);
    app.apply(Event::Posts {
        room: ideas.clone(),
        posts: next.clone(),
        result: Ok(Vec::new()),
    });
    assert_eq!(starters(&app), 10);
    let shown = app.forum_posts().unwrap();
    let gone = shown
        .active
        .iter()
        .filter(|post| post.starter == Some(None));
    assert_eq!(gone.count(), 5);

    // App Lock lets go of them.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.forget_put_aside();
    app.dispatch(Action::SelectRoom(ideas));
    assert_eq!(starters(&app), 0);
}

/// A forum's older posts show at once as it opens again, until Discord's
/// first page of them takes their place.
#[test]
#[cfg(feature = "discord")]
fn a_forum_opened_again_shows_its_older_posts_until_their_page_comes() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "99", "properties": {"name": "Test"},
        "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions":
            (permission::VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY).to_string()}],
        "channels": [
            {"id": "11", "type": 0, "name": "general", "position": 0},
            {"id": "15", "type": 15, "name": "ideas", "position": 1},
            {"id": "16", "type": 15, "name": "bugs", "position": 2},
        ],
    }))
    .unwrap();
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::marked(server, ServerMarks::default(), |_| {
            ChannelMarks::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let ideas = "discord:10:15";
    let page = |ids: &[u32]| {
        let posts = ids.iter().map(|id| chat::ListedThread {
            room: format!("discord:10:{id}"),
            name: format!("Post {id}"),
            archived: true,
            ..Default::default()
        });
        Event::Threads {
            room: ideas.into(),
            query: None,
            offset: 0,
            result: Ok((posts.collect(), false)),
            starters: Vec::new(),
        }
    };
    let older = |app: &Application| -> Vec<String> {
        let shown = app.forum_posts().unwrap();
        shown
            .older
            .into_iter()
            .map(|post| post.thread.name)
            .collect()
    };
    app.dispatch(Action::SelectRoom(ideas.into()));
    assert!(older(&app).is_empty());
    app.apply(page(&[30, 31]));
    let listed = older(&app);
    assert_eq!(listed.len(), 2);
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let effects = app.dispatch(Action::SelectRoom(ideas.into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Threads { offset: 0, .. }))
    )));
    assert_eq!(older(&app), listed);
    app.apply(page(&[31]));
    assert_eq!(older(&app), ["Post 31"], "the one deleted since goes");
    // Only the last forum's are kept.
    app.dispatch(Action::SelectRoom("discord:10:16".into()));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.dispatch(Action::SelectRoom(ideas.into()));
    assert!(older(&app).is_empty());
    // Signed out with it and pins open, both close and neither is kept for
    // the next account.
    let general = "discord:10:11";
    app.apply(page(&[30, 31]));
    app.state.pins = Some(crate::application::Pins {
        room: general.into(),
        messages: Some(Ok(vec![message("d:9", false)])),
        ..Default::default()
    });
    app.forget_discord();
    assert!(app.state.forum.is_none() && app.state.pins.is_none());
    assert!(app.put_aside.forum.is_none());
    assert!(app.put_aside.pins_of(general).is_none());
}

/// What a forum's posts are gathered from tells of each change to them,
/// and of nothing else: the window gathers thousands only then.
#[test]
#[cfg(feature = "discord")]
fn a_forum_is_seen_to_change_only_as_its_posts_do() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let server = |id: &str, forum: &str| {
        ready::server(&serde_json::json!({
            "id": id, "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": id, "name": "@everyone", "position": 0, "permissions":
                (permission::VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY).to_string()}],
            "channels": [{"id": forum, "type": 15, "name": "ideas", "position": 1}],
            "threads": [],
        }))
        .unwrap()
    };
    let marked =
        |server| MarkedServer::marked(server, ServerMarks::default(), |_| ChannelMarks::default());
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![marked(server("10", "15")), marked(server("20", "25"))],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:15".into()));
    let seen = app.forum_seen();
    assert!(seen.is_some());
    assert_eq!(app.forum_seen(), seen);
    // Another server's news is none of it.
    let mut snapshot = Snapshot::clone(app.discord.as_ref().unwrap());
    Arc::make_mut(&mut snapshot.servers[1].server).name = "Other".into();
    app.apply(discord_event(snapshot));
    assert_eq!(app.forum_seen(), seen);
    // A post made in this one is.
    change_server(&mut app, |server| {
        server.put_thread(&serde_json::json!({
            "id": "45", "type": 11, "name": "Dark mode", "parent_id": "15",
            "guild_id": "10", "last_message_id": "45",
            "thread_metadata": {"archived": false, "locked": false},
        }));
    });
    let made = app.forum_seen();
    assert_ne!(made, seen);
    // So are its first messages, a search and the content filters.
    let room = "discord:10:15".to_owned();
    app.apply(Event::Posts {
        room,
        posts: vec!["discord:10:45".into()],
        result: Ok(vec![("discord:10:45".into(), None)]),
    });
    let came = app.forum_seen();
    assert_ne!(came, made);
    app.dispatch(Action::SearchPosts("dark".into()));
    let searched = app.forum_seen();
    assert_ne!(searched, came);
    let _ = Arc::make_mut(&mut app.state.discord_privacy);
    assert_ne!(app.forum_seen(), searched);
}

#[test]
#[cfg(feature = "discord")]
fn a_forums_header_sorts_filters_and_lays_out_its_posts_and_edits_its_tags() {
    use crate::application::{ForumSort, ForumTagsInput, ForumViewChange};
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let post = |id: &str, name: &str, last: &str, tags: &[&str]| {
        serde_json::json!({
            "id": id, "type": 11, "name": name, "parent_id": "15", "guild_id": "10",
            "last_message_id": last, "applied_tags": tags, "message_count": 2,
            "thread_metadata": {"archived": false, "locked": false},
        })
    };
    let snapshot = |manage: bool| {
        let mut bits =
            permission::VIEW_CHANNEL | permission::SEND_MESSAGES | permission::READ_MESSAGE_HISTORY;
        if manage {
            bits |= permission::MANAGE_CHANNELS;
        }
        let server = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": bits.to_string()}],
            "channels": [
                {"id": "11", "type": 0, "name": "general", "position": 0},
                {"id": "15", "type": 15, "name": "ideas", "position": 1, "default_forum_layout": 2,
                 "available_tags": [
                     {"id": "7", "name": "Bug", "emoji_id": null, "emoji_name": "🐛"},
                     {"id": "8", "name": "Idea", "emoji_id": "9", "emoji_name": "idea", "moderated": true},
                 ]},
            ],
            // Made in this order; the oldest has the newest message.
            "threads": [
                post("40", "Oldest", "70", &["7"]),
                post("50", "Middle", "55", &["8"]),
                post("60", "Newest", "60", &[]),
            ],
        }))
        .unwrap();
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            servers: vec![MarkedServer::from(server)],
            ..Default::default()
        })
    };
    let mut app = Application::default();
    app.apply(snapshot(true));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:15".into()));
    let names = |app: &Application| -> Vec<String> {
        let posts = app.forum_posts().unwrap();
        posts
            .active
            .iter()
            .map(|post| post.thread.name.clone())
            .collect()
    };
    // By Recent Activity, as the forum sorts, and as a gallery, as it lays
    // them out.
    assert_eq!(names(&app), ["Oldest", "Newest", "Middle"]);
    let posts = app.forum_posts().unwrap();
    assert!(posts.gallery && !posts.by_creation && !posts.filtered);
    app.dispatch(Action::ForumView(ForumViewChange::Sort(
        ForumSort::Creation,
    )));
    assert_eq!(names(&app), ["Newest", "Middle", "Oldest"]);
    app.dispatch(Action::ForumView(ForumViewChange::Gallery(false)));
    assert!(!app.forum_posts().unwrap().gallery);
    // A tag shows only the posts with it; two, those with either.
    app.dispatch(Action::ForumView(ForumViewChange::Tag("7".into())));
    assert_eq!(names(&app), ["Oldest"]);
    assert!(app.forum_posts().unwrap().filtered);
    app.dispatch(Action::ForumView(ForumViewChange::Tag("8".into())));
    assert_eq!(names(&app), ["Middle", "Oldest"]);
    // Or those with both.
    app.dispatch(Action::ForumView(ForumViewChange::MatchAll(true)));
    assert!(names(&app).is_empty());
    assert!(app.forum_posts().unwrap().match_all);
    app.dispatch(Action::ForumView(ForumViewChange::MatchAll(false)));
    // A tag the forum hasn't is no filter; chosen again, one goes.
    app.dispatch(Action::ForumView(ForumViewChange::Tag("99".into())));
    app.dispatch(Action::ForumView(ForumViewChange::Tag("8".into())));
    assert_eq!(names(&app), ["Oldest"]);
    app.dispatch(Action::ForumView(ForumViewChange::ClearTags));
    assert_eq!(names(&app).len(), 3);
    // One chosen, then deleted by a moderator, hides no post: its button
    // went with it.
    app.dispatch(Action::ForumView(ForumViewChange::Tag("8".into())));
    assert_eq!(names(&app), ["Middle"]);
    change_server(&mut app, |server| {
        let forum = server
            .text_channels
            .iter_mut()
            .find(|channel| channel.id == "15")
            .and_then(|channel| channel.forum.as_mut())
            .unwrap();
        forum.tags.retain(|tag| tag.id != "8");
    });
    assert_eq!(names(&app).len(), 3);
    assert!(!app.forum_posts().unwrap().filtered);
    app.dispatch(Action::ForumView(ForumViewChange::ClearTags));
    app.apply(snapshot(true));

    // Edit Tags starts from the forum's, emoji and all.
    assert!(app.may_edit_forum_tags("discord:10:15"));
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    let editor = |app: &Application| app.state.forum().unwrap().editor.clone().unwrap();
    let tags = editor(&app).tags;
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].emoji_name.as_deref(), Some("🐛"));
    assert_eq!(
        (tags[1].emoji_id.as_deref(), tags[1].moderated),
        (Some("9"), true)
    );
    // Renamed, one deleted, one added without a name: it asks for one.
    app.dispatch(Action::ForumTags(ForumTagsInput::Name(0, "Bugs".into())));
    app.dispatch(Action::ForumTags(ForumTagsInput::Remove(1)));
    app.dispatch(Action::ForumTags(ForumTagsInput::Add));
    assert!(
        app.dispatch(Action::ForumTags(ForumTagsInput::Save))
            .is_empty()
    );
    assert_eq!(
        editor(&app).error.as_deref(),
        Some("Every tag needs a name.")
    );
    app.dispatch(Action::ForumTags(ForumTagsInput::Name(1, " Docs ".into())));
    // The picker's emoji, a custom one by its id, then one typed.
    app.dispatch(Action::ForumTags(ForumTagsInput::Pick(1, "idea:9".into())));
    let picked = editor(&app).tags.swap_remove(1);
    assert_eq!(
        (picked.emoji_id.as_deref(), picked.emoji_name.as_deref()),
        (Some("9"), Some("idea"))
    );
    app.dispatch(Action::ForumTags(ForumTagsInput::Emoji(1, "📚".into())));
    app.dispatch(Action::ForumTags(ForumTagsInput::Moderated(1, true)));
    let effects = app.dispatch(Action::ForumTags(ForumTagsInput::Save));
    let sent = match effects.as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::ForumTags { room, tags }))]
            if room == "discord:10:15" =>
        {
            tags.clone()
        }
        _ => panic!("the tags go to Discord"),
    };
    assert_eq!(sent[0].id.as_deref(), Some("7"));
    assert_eq!(sent[0].name, "Bugs");
    assert_eq!(
        (
            sent[1].id.as_deref(),
            sent[1].name.as_str(),
            sent[1].emoji_name.as_deref()
        ),
        (None, "Docs", Some("📚"))
    );
    assert!(sent[1].moderated);
    // Nothing changes while Discord takes them; a refusal says why.
    assert!(editor(&app).saving);
    app.dispatch(Action::ForumTags(ForumTagsInput::Remove(0)));
    assert_eq!(editor(&app).tags.len(), 2);
    app.apply(Event::ForumTagsSaved {
        room: "discord:10:15".into(),
        result: Err("Couldn't save the tags: Missing Permissions".into()),
    });
    assert!(!editor(&app).saving);
    assert!(editor(&app).error.is_some());
    // An earlier save's answer leaves an editor that isn't saving.
    let saved = || Event::ForumTagsSaved {
        room: "discord:10:15".into(),
        result: Ok(()),
    };
    app.apply(saved());
    assert!(app.state.forum().unwrap().editor.is_some());
    app.dispatch(Action::ForumTags(ForumTagsInput::Save));
    app.apply(saved());
    assert!(app.state.forum().unwrap().editor.is_none());
    // Closed with something changed, it's held back once.
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    app.dispatch(Action::ForumTags(ForumTagsInput::Name(0, "Bugs".into())));
    app.dispatch(Action::ForumTags(ForumTagsInput::Close));
    assert!(editor(&app).error.is_some());
    app.dispatch(Action::ForumTags(ForumTagsInput::Close));
    assert!(app.state.forum().unwrap().editor.is_none());
    // The forum's own settings have it too, and save on their own.
    app.dispatch(Action::OpenChannelSettings("discord:10:15".into()));
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    assert!(
        app.state.forum_tags_editor().is_none(),
        "nothing loaded yet"
    );
    app.apply(Event::ChannelLoaded {
        room: "discord:10:15".into(),
        result: Ok(crate::chat::ChannelSettings {
            name: "ideas".into(),
            forum: Some(crate::chat::ForumDefaults::default()),
            ..Default::default()
        }),
    });
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    assert_eq!(app.state.forum_tags_editor().unwrap().tags.len(), 2);
    assert!(app.state.forum().unwrap().editor.is_none());
    app.dispatch(Action::ForumTags(ForumTagsInput::Name(0, "Bugs".into())));
    assert_eq!(
        app.dispatch(Action::ForumTags(ForumTagsInput::Save)).len(),
        1
    );
    app.apply(saved());
    assert!(app.state.forum_tags_editor().is_none());
    // Tags changed and not saved hold the settings open once, by Close or
    // Delete Channel, saying so; opened only, they don't.
    for leave in [ChannelInput::Close, ChannelInput::Delete] {
        app.dispatch(Action::ForumTags(ForumTagsInput::Open));
        app.dispatch(Action::ForumTags(ForumTagsInput::Name(0, "Bugs".into())));
        app.dispatch(Action::ChannelSettings(leave.clone()));
        let said = |app: &Application| {
            let editor = app.state.forum_tags_editor().expect("still open");
            editor.error.is_some()
        };
        assert!(said(&app), "{leave:?}");
        // Written on, it's said again; left as it is, they go.
        app.dispatch(Action::ForumTags(ForumTagsInput::Name(0, "Bug".into())));
        assert!(!said(&app));
        app.dispatch(Action::ChannelSettings(leave.clone()));
        assert!(said(&app));
        app.dispatch(Action::ChannelSettings(leave));
        assert!(app.state.channel_settings.is_none());
        app.dispatch(Action::OpenChannelSettings("discord:10:15".into()));
        app.apply(Event::ChannelLoaded {
            room: "discord:10:15".into(),
            result: Ok(crate::chat::ChannelSettings {
                name: "ideas".into(),
                forum: Some(crate::chat::ForumDefaults::default()),
                ..Default::default()
            }),
        });
    }
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    app.dispatch(Action::ChannelSettings(ChannelInput::Close));
    assert!(app.state.channel_settings.is_none());
    // Without Manage Channels, there's no Edit Tags.
    app.apply(snapshot(false));
    assert!(!app.may_edit_forum_tags("discord:10:15"));
    app.dispatch(Action::ForumTags(ForumTagsInput::Open));
    assert!(app.state.forum().unwrap().editor.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_forum_post_needs_a_title_a_message_and_a_tag_the_forum_requires() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let backend = |effects: Vec<Effect>| -> Vec<Command> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(command) => Some(command),
                _ => None,
            })
            .collect()
    };
    let folder = tempfile::tempdir().unwrap();
    let crash = folder.path().join("crash.png");
    std::fs::File::create(&crash).unwrap().set_len(3).unwrap();
    let server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "99", "properties": {"name": "Test"},
        "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": (
            permission::VIEW_CHANNEL | permission::SEND_MESSAGES
                | permission::READ_MESSAGE_HISTORY | permission::ATTACH_FILES).to_string()}],
        "channels": [
            {"id": "11", "type": 0, "name": "general", "position": 0},
            {"id": "15", "type": 15, "name": "ideas", "position": 1, "flags": 16,
             "available_tags": [
                 {"id": "7", "name": "Bug", "emoji_id": null, "emoji_name": "🐛"},
                 {"id": "8", "name": "Idea", "emoji_id": null, "emoji_name": "💡"},
                 {"id": "9", "name": "Done", "moderated": true, "emoji_id": null, "emoji_name": "✅"},
             ]},
            {"id": "16", "type": 15, "name": "bugs", "position": 2},
        ],
    }))
    .unwrap();
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::from(server)],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let ideas = "discord:10:15".to_owned();
    app.dispatch(Action::SelectRoom(ideas.clone()));
    assert!(app.can_post(), "Send Messages is enough");
    // A moderated tag is for those who manage threads.
    let tags: Vec<_> = app
        .post_tags(&ideas)
        .into_iter()
        .map(|tag| tag.id)
        .collect();
    assert_eq!(tags, ["7", "8"]);

    app.dispatch(Action::NewPost);
    let error = |app: &Application| app.state.new_post().and_then(|post| post.error.clone());
    assert!(backend(app.dispatch(Action::CreatePost)).is_empty());
    assert_eq!(error(&app).as_deref(), Some("A title is required"));

    // A title is one line of at most 100 characters.
    app.dispatch(Action::WriteNewPost {
        title: Some(format!("Crash\n{}", "x".repeat(120))),
        body: None,
    });
    let title = app.state.new_post().unwrap().title.clone();
    assert!(title.starts_with("Crash x") && title.chars().count() == POST_TITLE_LIMIT);
    app.dispatch(Action::WriteNewPost {
        title: Some("Crash when pasting".into()),
        body: None,
    });
    assert!(backend(app.dispatch(Action::CreatePost)).is_empty());
    assert_eq!(error(&app).as_deref(), Some("A message is required"));

    // A file is a message too, and the forum requires a tag.
    app.dispatch(Action::Stage(vec![crash.clone()]));
    assert!(backend(app.dispatch(Action::CreatePost)).is_empty());
    assert_eq!(
        error(&app).as_deref(),
        Some("A tag is required to create a post in this channel")
    );
    for tag in ["9", "8", "7", "8"] {
        app.dispatch(Action::TogglePostTag(tag.into()));
    }
    assert_eq!(app.state.new_post().unwrap().tags, ["7"]);
    app.dispatch(Action::WriteNewPost {
        title: None,
        body: Some("x".repeat(2_001)),
    });
    assert!(backend(app.dispatch(Action::CreatePost)).is_empty());
    assert_eq!(
        error(&app).as_deref(),
        Some("Discord messages are at most 2000 characters.")
    );
    app.dispatch(Action::WriteNewPost {
        title: None,
        body: Some("@Ann it closes.\n".into()),
    });
    app.state.members = Some(Ok(Arc::new(vec![member("2", "Ann")])));
    let posted = backend(app.dispatch(Action::CreatePost));
    assert!(matches!(
        posted.as_slice(),
        [Command::Discord(DiscordCommand::PostInForum { room, title, tags, body, files })]
            if *room == ideas && title == "Crash when pasting" && tags == &["7"]
                && body == "<@2> it closes." && files.len() == 1 && files[0].path == crash
    ));
    // Nothing changes while it's on its way, and a refusal says why.
    app.dispatch(Action::TogglePostTag("8".into()));
    assert_eq!(app.state.new_post().unwrap().tags, ["7"]);
    app.apply(Event::ForumPosted {
        room: ideas.clone(),
        result: Err("Couldn't create the post: Missing Access".into()),
    });
    assert!(!app.state.new_post().unwrap().posting);
    assert!(error(&app).is_some_and(|error| error.contains("Missing Access")));

    // A tag deleted since it was chosen stays out; once made, the form and
    // its files go.
    app.state.new_posts[0].tags = vec!["77".into(), "7".into()];
    assert!(matches!(
        backend(app.dispatch(Action::CreatePost)).as_slice(),
        [Command::Discord(DiscordCommand::PostInForum { tags, .. })] if tags == &["7"]
    ));
    app.apply(Event::ForumPosted {
        room: ideas.clone(),
        result: Ok("discord:10:70".into()),
    });
    assert!(app.state.new_posts.is_empty());
    assert!(app.state.staged().is_empty());

    // What was written stays while another room shows, and closing asks
    // first.
    app.dispatch(Action::NewPost);
    app.dispatch(Action::WriteNewPost {
        title: Some("Later".into()),
        body: None,
    });
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(app.state.new_post().is_none());
    app.dispatch(Action::SelectRoom(ideas));
    assert_eq!(app.state.new_post().unwrap().title, "Later");
    app.dispatch(Action::CloseNewPost);
    assert!(app.state.new_post().unwrap().leaving);
    app.dispatch(Action::StayInNewPost);
    assert!(!app.state.new_post().unwrap().leaving);
    app.dispatch(Action::LeaveNewPost);
    assert!(app.state.new_posts.is_empty());

    // Files dropped on the forum open the form.
    app.dispatch(Action::Stage(vec![crash]));
    assert!(app.state.new_post().is_some());
    assert_eq!(app.state.staged().len(), 1);

    // Another forum's form is its own, and leaves this one as it was.
    app.dispatch(Action::WriteNewPost {
        title: Some("First".into()),
        body: None,
    });
    app.dispatch(Action::SelectRoom("discord:10:16".into()));
    app.dispatch(Action::NewPost);
    assert_eq!(app.state.new_post().unwrap().title, "");
    app.dispatch(Action::SelectRoom("discord:10:15".into()));
    assert_eq!(app.state.new_post().unwrap().title, "First");
}

/// General's new-thread form, sent with `body` and waiting for Discord.
pub(super) fn starting_thread(body: &str) -> NewThread {
    let mut form = NewThread::default();
    form.room = "general".into();
    form.body = body.into();
    form.starting = true;
    form
}

/// A form not sent yet let go of its first message with the channel, and
/// with a thread shown beside it: it's the channel's draft again, before
/// what was written there since.
#[test]
fn a_new_threads_first_message_goes_back_to_its_channels_draft() {
    let written = |body: &str| {
        let mut form = starting_thread(body);
        form.starting = false;
        form
    };
    let draft = |app: &Application| app.state.drafts.get("general").cloned();
    let mut app = connected();
    app.dispatch(Action::Open("general".into()));
    app.state.new_thread = Some(written("Who's driving?"));
    let effects = app.dispatch(Action::SelectRoom("games".into()));
    assert!(app.state.new_thread.is_none());
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::SaveDraft { room, body })
            if room == "general" && body == "Who's driving?"
    )));
    assert_eq!(draft(&app).as_deref(), Some("Who's driving?"));

    app.state.new_thread = Some(written("Snacks?"));
    app.state.drafts.insert("general".into(), "Later".into());
    app.show_aside("discord:10:500".into());
    assert_eq!(draft(&app).as_deref(), Some("Snacks?\nLater"));
    // Nothing written changes nothing.
    app.state.new_thread = Some(written("  "));
    assert!(app.drop_new_thread().is_empty());
    assert_eq!(draft(&app).as_deref(), Some("Snacks?\nLater"));
}

#[test]
fn a_thread_being_made_keeps_its_first_message_when_another_room_shows() {
    let mut app = connected();
    app.dispatch(Action::Open("general".into()));
    app.state.new_thread = Some(starting_thread("Who's driving?"));
    app.dispatch(Action::SelectRoom("games".into()));
    assert!(
        app.state.new_thread.is_some(),
        "kept while Discord makes the thread"
    );
    assert!(app.state.new_thread().is_none(), "out of sight");
    let thread = "discord:10:500".to_owned();
    let effects = app.apply(Event::ThreadStarted {
        room: "general".into(),
        result: Ok(thread.clone()),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::SaveDraft { room, body })]
            if *room == thread && *body == "Who's driving?"
    ));
    assert!(app.state.new_thread.is_none());
    assert_eq!(
        app.state.drafts.get(&thread).map(String::as_str),
        Some("Who's driving?")
    );
    // Refused meanwhile, it's the channel's draft again.
    app.state.new_thread = Some(starting_thread("Snacks?"));
    app.apply(Event::ThreadStarted {
        room: "general".into(),
        result: Err("no".into()),
    });
    assert!(app.state.new_thread.is_none());
    assert_eq!(
        app.state.drafts.get("general").map(String::as_str),
        Some("Snacks?")
    );
}

/// Two servers, the first with two text channels, a voice channel and a
/// thread of its first, and two DMs.
fn split_places() -> Application {
    let room = |guild: &str, channel: &str, direct: bool| ChatRoom {
        id: crate::discord::room_id(guild, channel),
        network: Network::Discord,
        capabilities: Network::Discord.capabilities(),
        ..preview_room("x", channel, direct, 2)
    };
    let mut app = connected();
    app.state.rooms = [
        room("10", "21", false),
        room("10", "22", false),
        ChatRoom {
            voice: true,
            ..room("10", "23", false)
        },
        ChatRoom {
            parent: Some("discord:10:21".into()),
            ..room("10", "30", false)
        },
        room("11", "41", false),
        room("@me", "51", true),
        room("@me", "52", true),
    ]
    .into_iter()
    .map(Arc::new)
    .collect();
    let server = |id: &str, channels: &[&str]| {
        Arc::new(ChatServer {
            id: id.into(),
            name: id.into(),
            channels: channels.iter().map(|id| (*id).into()).collect(),
            discord: true,
            ..Default::default()
        })
    };
    app.state.servers = vec![
        server(
            "discord:10",
            &[
                "discord:10:21",
                "discord:10:22",
                "discord:10:23",
                "discord:10:24",
                "discord:10:30",
            ],
        ),
        server("discord:11", &["discord:11:41"]),
    ];
    app.state.navigation = Navigation::Server("discord:10".into());
    app.state.list_changes += 1;
    app.state.selected = Some("discord:10:21".into());
    app
}

fn beside(app: &Application) -> Option<&str> {
    app.state.aside.as_ref().map(|aside| aside.room.as_str())
}

#[test]
fn a_conversation_opens_beside_and_its_close_forgets_it() {
    let mut app = split_places();
    let effects = app.dispatch(Action::OpenBeside("discord:10:22".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Aside(Some(room)))] if room == "discord:10:22"
    ));
    assert!(app.state.split_shown());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:21"));
    // Its draft is its own.
    app.dispatch(Action::SetAsideDraft("there".into()));
    assert_eq!(app.state.draft(), "");
    assert_eq!(app.state.drafts["discord:10:22"], "there");
    let effects = app.dispatch(Action::CloseAside);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Aside(None))]
    ));
    assert!(app.state.split.is_none() && app.state.aside.is_none());
}

#[test]
fn only_a_conversation_of_the_same_place_opens_beside() {
    let mut app = split_places();
    for room in [
        "discord:10:21",
        "discord:10:23",
        "discord:10:30",
        "discord:11:41",
        "discord:@me:51",
        "nowhere",
    ] {
        assert!(!app.state.can_split(room), "{room}");
        assert!(app.dispatch(Action::OpenBeside(room.into())).is_empty());
        assert!(app.state.split.is_none());
    }
    app.state.selected = Some("discord:@me:51".into());
    assert!(app.state.can_split("discord:@me:52"));
    assert!(!app.state.can_split("discord:10:21"));
}

#[test]
fn the_conversation_beside_waits_while_it_has_no_place() {
    let mut app = split_places();
    app.dispatch(Action::OpenBeside("discord:10:22".into()));
    // A thread takes its place, and gives it back.
    app.dispatch(Action::OpenAside("discord:10:30".into()));
    assert_eq!(beside(&app), Some("discord:10:30"));
    assert!(!app.state.split_shown());
    app.dispatch(Action::CloseAside);
    assert_eq!(beside(&app), Some("discord:10:22"));
    // The window has no room, then has.
    app.dispatch(Action::FoldSplit(true));
    assert_eq!(beside(&app), None);
    app.dispatch(Action::FoldSplit(false));
    assert_eq!(beside(&app), Some("discord:10:22"));
    // Opened itself, it isn't beside too; another server's has no place
    // for it; back at the first, it shows again.
    for (open, shown) in [
        ("discord:10:22", None),
        ("discord:10:21", Some("discord:10:22")),
        ("discord:11:41", None),
        ("discord:10:21", Some("discord:10:22")),
    ] {
        app.dispatch(Action::Open(open.into()));
        assert_eq!(app.state.selected.as_deref(), Some(open));
        assert_eq!(beside(&app), shown, "beside {open}");
        assert_eq!(app.state.split.as_deref(), Some("discord:10:22"));
    }
}

#[test]
fn the_conversation_beside_stays_as_another_channel_opens() {
    let mut app = split_places();
    let mut third = (*app.state.rooms[0]).clone();
    third.id = "discord:10:24".into();
    app.state.rooms.push(Arc::new(third));
    app.state.list_changes += 1;
    app.dispatch(Action::OpenBeside("discord:10:22".into()));
    let effects = app.dispatch(Action::SelectRoom("discord:10:24".into()));
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:24"));
    assert_eq!(beside(&app), Some("discord:10:22"));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Aside(_)))),
        "it isn't asked for again"
    );
}

#[test]
fn a_conversation_kept_from_the_last_start_waits_for_the_window() {
    let mut app = split_places();
    app.dispatch(Action::KeepSplit(Some("discord:10:22".into())));
    assert_eq!(beside(&app), None);
    app.dispatch(Action::FoldSplit(false));
    assert_eq!(beside(&app), Some("discord:10:22"));
}

#[test]
fn a_dm_beside_mentions_its_own_people() {
    let mut app = split_places();
    app.state.navigation = Navigation::DirectMessages;
    app.state.selected = Some("discord:@me:51".into());
    let by = |id: &str, name: &str| ChatMessage {
        sender: format!("discord:{id}"),
        author: name.into(),
        ..message("d:1", false)
    };
    app.state.messages = Arc::new(timeline(vec![by("1", "Ann")]));
    app.dispatch(Action::OpenBeside("discord:@me:52".into()));
    app.state.aside.as_mut().unwrap().messages = Arc::new(timeline(vec![by("2", "Bea")]));
    let names = |app: &Application| {
        app.state
            .mention_candidates()
            .into_iter()
            .map(|candidate| candidate.name)
            .collect::<Vec<_>>()
    };
    assert!(names(&app).contains(&"Ann".to_owned()));
    assert!(!names(&app).contains(&"Bea".to_owned()));
    app.dispatch(Action::MentionBeside(true));
    assert!(names(&app).contains(&"Bea".to_owned()));
    assert!(!names(&app).contains(&"Ann".to_owned()));
}
