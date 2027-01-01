//! Discord's direct messages, groups and friends.

use super::*;

#[test]
fn new_dms_find_people_on_both_networks_and_open_once_listed() {
    let mut app = connected();
    assert!(matches!(
        app.dispatch(Action::OpenNewDm).as_slice(),
        [Effect::Backend(Command::FindPeople { query })] if query.is_empty()
    ));
    app.dispatch(Action::NewDmQuery("sa".into()));
    let contact = |id: &str, name: &str, discord: bool| Contact {
        id: id.into(),
        name: name.into(),
        avatar: None,
        detail: String::new(),
        discord,
    };
    app.apply(Event::People {
        query: "sa".into(),
        discord: false,
        people: vec![contact("@sam:test", "Sam", false)],
    });
    app.apply(Event::People {
        query: "sa".into(),
        discord: true,
        people: vec![contact("5", "Sasha", true)],
    });
    // An answer to an older query is dropped.
    app.apply(Event::People {
        query: "s".into(),
        discord: true,
        people: vec![contact("6", "Sid", true)],
    });
    let new_dm = app.state.new_dm.clone().unwrap();
    let names: Vec<_> = new_dm.people().map(|person| person.name.as_str()).collect();
    assert_eq!(names, ["Sasha", "Sam"]);
    assert!(matches!(
        app.dispatch(Action::StartDm(new_dm.matrix[0].clone())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: false })] if id == "@sam:test"
    ));
    assert!(
        app.dispatch(Action::StartDm(new_dm.matrix[0].clone()))
            .is_empty(),
        "one at a time"
    );
    app.apply(Event::DmStarted(Err("offline".into())));
    let new_dm = app.state.new_dm.as_ref().unwrap();
    assert!(!new_dm.starting && new_dm.error.as_deref() == Some("offline"));
    app.dispatch(Action::StartDm(contact("@sam:test", "Sam", false)));
    // The room isn't listed yet; it opens when it is.
    app.apply(Event::DmStarted(Ok("!sam".into())));
    assert!(app.state.new_dm.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    let mut rooms = owned(&app.state.rooms);
    rooms.push(preview_room("!sam", "Sam", true, 2));
    let effects = app.apply(Event::Rooms(RoomIndex {
        rooms,
        servers: owned(&app.state.servers),
    }));
    assert_eq!(app.state.selected.as_deref(), Some("!sam"));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Open(id)) if id == "!sam"))
    );
}

#[test]
#[cfg(feature = "discord")]
fn discord_text_channels_write_without_matrix_trust_and_read_once_read() {
    use backcord_discord::{
        ready::{Access, Channel, Server},
        service::{Snapshot, Status},
    };
    let snapshot = |unread: bool| Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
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
                ..Default::default()
            },
            &[
                (
                    "21",
                    ChannelMarks {
                        unread,
                        ..Default::default()
                    },
                ),
                (
                    "22",
                    ChannelMarks {
                        access: Access::Locked,
                        ..Default::default()
                    },
                ),
            ],
        )],
        ..Default::default()
    };
    let mut app = connected();
    app.state.trusted = false;
    app.dispatch(Action::SyncDiscordReads(true));
    app.apply(discord_event(snapshot(true)));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let effects = app.dispatch(Action::SelectRoom("discord:10:21".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Open(id))] if id == "discord:10:21"
    ));
    let effects = app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    assert!(effects.is_empty(), "shown, but not read yet");
    // Read once its newest message is in view, with the window in front.
    assert!(matches!(
        app.dispatch(Action::Reading(true)).as_slice(),
        [Effect::Backend(Command::MarkRead { room, sync: true })] if room == "discord:10:21"
    ));
    assert!(app.state.can_write(), "Discord doesn't need Matrix trust");
    assert!(app.state.can_attach());
    assert!(
        app.apply(discord_event(snapshot(false))).is_empty(),
        "a read channel isn't marked again"
    );

    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![ChatMessage {
            item: "d:1".into(),
            body: "kept".into(),
            ..Default::default()
        }]),
    });
    app.apply(Event::Members {
        room: "discord:10:21".into(),
        readers: None,
        members: Ok(vec![]),
    });
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    assert!(!app.state.room_ready, "a channel not shown before loads");
    app.apply(Event::Timeline {
        room: "discord:10:22".into(),
        messages: timeline(vec![ChatMessage {
            item: "d:2".into(),
            body: "Out now".into(),
            can_react: true,
            ..Default::default()
        }]),
    });
    assert!(!app.state.can_write(), "read-only channel");
    // It takes reactions all the same, as Add Reactions isn't sending.
    assert_eq!(app.state.reacts_in("discord:10:22"), chat::Reacts::Any);
    let effects = app.dispatch(Action::React {
        item: "d:2".into(),
        key: "🎉".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::React { room, .. })] if room == "discord:10:22"
    ));
    // Back to general: shown as it was left at once, while the backend
    // sends it afresh.
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    assert!(app.state.room_ready);
    assert_eq!(app.state.messages[0].body, "kept");
    assert_eq!(app.state.members, Some(Ok(Arc::new(vec![]))));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    app.apply(discord_event(Snapshot {
        status: Status::Offline("Reconnecting".into()),
        ..snapshot(false)
    }));
    assert!(!app.state.can_write(), "sending waits for Discord");
    assert_eq!(app.state.reacts_in("discord:10:21"), chat::Reacts::None);
}

#[test]
#[cfg(feature = "discord")]
fn discord_dms_list_with_their_pictures_and_read_once_read() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let mut app = connected();
    app.state.trusted = false;
    let effects = app.apply(discord_event(Snapshot {
        status: Status::Online,
        conversations: vec![
            Arc::new(Conversation {
                id: "30".into(),
                name: "Ann".into(),
                avatar: Some("ann.png".into()),
                people: 2,
                unread: true,
                mentions: 2,
                ..Default::default()
            }),
            Arc::new(Conversation {
                id: "31".into(),
                name: "Weekend".into(),
                group: true,
                people: 3,
                ..Default::default()
            }),
        ],
        ..Default::default()
    }));
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) if urls.iter().any(|url| url == "ann.png")
        )),
        "off-screen list avatars wait for the UI"
    );
    assert!(matches!(
        app.dispatch(Action::LoadPictures(vec!["ann.png".into()])).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls)))] if urls == &["ann.png"]
    ));
    let listed: Vec<_> = app
        .state
        .scoped_rooms()
        .filter(|room| room.network == Network::Discord)
        .map(|room| (room.id.as_str(), room.members, room.mentions))
        .collect();
    assert_eq!(
        listed,
        [("discord:@me:30", 2, 2), ("discord:@me:31", 3, 0)],
        "Discord's order, after the Matrix DMs"
    );
    let effects = app.dispatch(Action::SelectRoom("discord:@me:30".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Open(id))] if id == "discord:@me:30"
    ));
    app.dispatch(Action::Reading(true));
    let effects = app.apply(Event::Timeline {
        room: "discord:@me:30".into(),
        messages: timeline(vec![]),
    });
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Backend(Command::MarkRead { room, .. })] if room == "discord:@me:30"
        ),
        "read as it shows, its newest message in view"
    );
    assert!(app.state.can_write(), "Discord DMs don't need Matrix trust");
    assert!(!app.state.lists_members(), "a DM lists no members");
    app.dispatch(Action::SelectRoom("discord:@me:31".into()));
    assert!(app.state.lists_members(), "a group DM does");
}

#[test]
#[cfg(feature = "discord")]
fn discord_friends_are_listed_and_messaged() {
    use backcord_discord::{
        member_list::Presence as Discord,
        service::{Conversation, Friend, Snapshot, Status},
    };
    let friend = |id: &str, name: &str, presence| Friend {
        decoration: None,
        user_id: id.into(),
        name: name.into(),
        avatar: format!("{id}.png"),
        nickname: None,
        since: None,
        presence,
        activity: None,
        activities: Default::default(),
    };
    let snapshot = |dms: &[(&str, &str)]| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friends: vec!["2".into(), "3".into()].into(),
        friend_list: vec![
            Friend {
                decoration: None,
                activity: Some("making tea".into()),
                activities: Default::default(),
                // Friends since 2026-09-01, in milliseconds.
                since: Some(1_788_253_200_000),
                ..friend("2", "Ann", Some(Discord::Idle))
            },
            friend("3", "Bob", None),
        ]
        .into(),
        conversations: dms
            .iter()
            .map(|(id, person)| Conversation {
                id: (*id).into(),
                name: "DM".into(),
                person: Some((*person).into()),
                people: 2,
                ..Default::default()
            })
            .map(Arc::new)
            .collect(),
        ..Default::default()
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(&[("30", "2")])));
    assert_eq!(
        app.state.friends[0],
        chat::Friend {
            decoration: None,
            id: "2".into(),
            name: "Ann".into(),
            nickname: None,
            avatar: Some("2.png".into()),
            presence: Some(chat::Presence::Idle),
            activity: Some("making tea".into()),
            activities: Default::default(),
            since: Some(1_788_253_200_000),
        }
    );
    // What a friend is up to counts apart from who the friends are, which
    // the server and channel lists are made from.
    let before = Snapshot::clone(app.discord.as_ref().unwrap());
    let counts = |app: &Application| (app.state.people_changes, app.state.people_set_changes);
    let (all, set) = counts(&app);
    let mut busy = before.clone();
    Arc::make_mut(&mut busy.friend_list)[0].activity = Some("reading".into());
    app.apply(discord_event(busy));
    assert_eq!(counts(&app), (all + 1, set));
    let mut renamed = before.clone();
    Arc::make_mut(&mut renamed.friend_list)[0].name = "Anna".into();
    app.apply(discord_event(renamed));
    assert_eq!(counts(&app), (all + 2, set + 1));
    app.apply(discord_event(before));
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert_eq!(app.state.selected, None);
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) if urls.iter().any(|url| url == "3.png")
        )),
        "off-screen list avatars wait for the UI"
    );
    assert!(matches!(
        app.dispatch(Action::LoadPictures(vec!["3.png".into()])).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls)))] if urls == &["3.png"]
    ));

    // With no conversation open, only a friend's DM has their profile.
    assert_eq!(
        app.state.person_choices("2"),
        [
            MenuChoice::Profile,
            MenuChoice::Message,
            MenuChoice::Block,
            MenuChoice::ReportUser,
            MenuChoice::CopyId
        ]
    );
    assert_eq!(
        app.state.person_choices("3"),
        [
            MenuChoice::Message,
            MenuChoice::Block,
            MenuChoice::ReportUser,
            MenuChoice::CopyId
        ]
    );

    // A friend with a DM opens it; one without has it started.
    app.dispatch(Action::MessagePerson("2".into()));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:30"));
    assert_eq!(app.state.dm_screen, None);
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert!(matches!(
        app.dispatch(Action::MessagePerson("3".into())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "3"
    ));
    app.apply(Event::DmStarted(Ok("discord:@me:31".into())));
    app.apply(discord_event(snapshot(&[("30", "2"), ("31", "3")])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:31"));
    assert!(
        app.dispatch(Action::MessagePerson("1".into())).is_empty(),
        "not oneself"
    );

    // A DM that couldn't start says why.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.apply(discord_event(snapshot(&[])));
    app.dispatch(Action::MessagePerson("2".into()));
    app.apply(Event::DmStarted(Err("Could not start the DM".into())));
    assert_eq!(app.state.notice.as_deref(), Some("Could not start the DM"));
}

#[test]
#[cfg(feature = "discord")]
fn anyone_is_messaged_from_their_menu_wherever_it_opens() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let snapshot = |dms: &[(&str, &str)]| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: dms
            .iter()
            .map(|(id, person)| Conversation {
                id: (*id).into(),
                name: "DM".into(),
                person: Some((*person).into()),
                people: 2,
                ..Default::default()
            })
            .map(Arc::new)
            .collect(),
        ..Default::default()
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(&[("30", "2")])));

    // The inbox's Mentions, over another DM: someone who mentioned this
    // account in a server, no friend, and known nowhere on screen. Their
    // profile card closes as their DM starts.
    app.dispatch(Action::Open("discord:@me:30".into()));
    app.state.profile = Some(Arc::new(ProfileView::default()));
    assert!(app.state.person("7").is_none());
    assert!(app.state.person_choices("7").contains(&MenuChoice::Message));
    assert!(matches!(
        app.dispatch(Action::MessagePerson("7".into())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "7"
    ));
    assert!(app.state.profile.is_none());
    app.apply(Event::DmStarted(Ok("discord:@me:32".into())));
    app.apply(discord_event(snapshot(&[("30", "2"), ("32", "7")])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:32"));
    assert_eq!(app.state.navigation, Navigation::DirectMessages);

    // Once it's listed, it opens from anywhere, the friends' screen too.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::MessagePerson("7".into()));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:32"));
    assert_eq!(app.state.dm_screen, None);

    // Not oneself, nor what isn't a Discord user's id.
    assert!(!app.state.person_choices("1").contains(&MenuChoice::Message));
    assert!(app.dispatch(Action::MessagePerson("1".into())).is_empty());
    assert!(
        app.dispatch(Action::MessagePerson(String::new()))
            .is_empty()
    );
    assert!(app.dispatch(Action::MessagePerson("Bob".into())).is_empty());

    // What Discord refuses is said.
    app.dispatch(Action::MessagePerson("8".into()));
    app.apply(Event::DmStarted(Err(
        "Cannot send messages to this user".into()
    )));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Cannot send messages to this user")
    );
}

#[test]
#[cfg(feature = "discord")]
fn discord_message_requests_are_answered_not_written_to() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let snapshot = |request: bool| Snapshot {
        status: Status::Online,
        conversations: vec![Arc::new(Conversation {
            id: "40".into(),
            name: "Erin".into(),
            people: 2,
            request,
            unread: true,
            ..Default::default()
        })],
        ..Default::default()
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(true)));
    assert_eq!(app.state.selected, None, "a request opens only when chosen");
    let room = &app.state.rooms[0];
    assert!(room.request && room.read_only && room.category == discord::REQUESTS);
    app.dispatch(Action::SelectRoom("discord:@me:40".into()));
    app.apply(Event::Timeline {
        room: "discord:@me:40".into(),
        messages: timeline(vec![]),
    });
    assert!(!app.state.can_write(), "replying waits for accepting");
    let effects = app.dispatch(Action::AnswerRequest(true));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AnswerRequest { room, accept: true }))] if room == "discord:@me:40"
    ));
    app.apply(discord_event(snapshot(false)));
    assert!(app.state.can_write(), "an accepted request is a DM");
    assert!(
        app.dispatch(Action::AnswerRequest(false)).is_empty(),
        "only requests are answered"
    );
}

#[test]
fn a_matrix_invitation_is_accepted_or_declined_where_requests_are() {
    let mut app = connected();
    app.apply(Event::Rooms(RoomIndex {
        rooms: vec![ChatRoom {
            request: true,
            read_only: true,
            category: discord::REQUESTS.into(),
            ..preview_room("!club:test", "Club", true, 2)
        }],
        servers: vec![],
    }));
    app.dispatch(Action::SelectRoom("!club:test".into()));
    app.apply(Event::Timeline {
        room: "!club:test".into(),
        messages: vec![],
    });
    assert!(!app.state.can_write(), "writing waits for accepting");
    for answer in [true, false] {
        let effects = app.dispatch(Action::AnswerRequest(answer));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::AnswerInvitation { room, accept })]
                if room == "!club:test" && *accept == answer
        ));
    }
}

#[test]
#[cfg(feature = "discord")]
fn discord_friend_requests_are_sent_answered_and_cancelled() {
    use backcord_discord::service::{FriendRequest, Snapshot, Status};
    let request = |id: &str, name: &str, incoming: bool| FriendRequest {
        user_id: id.into(),
        name: name.into(),
        username: None,
        avatar: format!("{id}.png"),
        incoming,
        spam: false,
        since: None,
    };
    let mut app = Application::default();
    let effects = app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friends: vec!["2".into()].into(),
        friend_requests: vec![request("3", "Erin", true), request("4", "Dave", false)].into(),
        ..Default::default()
    }));
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) if urls.iter().any(|url| url == "3.png")
        )),
        "off-screen list avatars wait for the UI"
    );
    assert!(matches!(
        app.dispatch(Action::LoadPictures(vec!["3.png".into()])).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls)))] if urls == &["3.png"]
    ));
    let relations: Vec<_> = ["1", "2", "3", "4", "5"]
        .into_iter()
        .map(|user| app.state.relation(user))
        .collect();
    assert_eq!(
        relations,
        [
            Relation::Me,
            Relation::Friend,
            Relation::Incoming,
            Relation::Outgoing,
            Relation::Stranger
        ]
    );
    // Someone's menu offers what fits how they stand with this account.
    use MenuChoice::*;
    let choices: Vec<_> = ["1", "2", "3", "4", "5"]
        .into_iter()
        .map(|user| app.state.person_choices(user))
        .collect();
    assert_eq!(
        choices,
        [
            vec![CopyId],
            vec![Message, Block, ReportUser, CopyId],
            vec![Message, AcceptFriend, Block, ReportUser, CopyId],
            vec![Message, CancelFriendRequest, Block, ReportUser, CopyId],
            vec![Message, AddFriend, Block, ReportUser, CopyId],
        ]
    );
    let sent = |effects: Vec<Effect>| -> Option<(String, bool)> {
        match effects.as_slice() {
            [Effect::Backend(Command::Discord(DiscordCommand::Friend { user, add }))] => {
                Some((user.clone(), *add))
            }
            _ => None,
        }
    };
    assert_eq!(
        sent(app.dispatch(Action::Befriend("5".into()))),
        Some(("5".into(), true))
    );
    assert_eq!(
        sent(app.dispatch(Action::Befriend("3".into()))),
        Some(("3".into(), true))
    );
    assert_eq!(
        sent(app.dispatch(Action::Befriend("4".into()))),
        None,
        "already sent"
    );
    assert_eq!(
        sent(app.dispatch(Action::Befriend("2".into()))),
        None,
        "already friends"
    );
    assert_eq!(
        sent(app.dispatch(Action::RemoveFriendRequest("4".into()))),
        Some(("4".into(), false))
    );
    assert_eq!(
        sent(app.dispatch(Action::RemoveFriendRequest("2".into()))),
        None,
        "not unfriending"
    );
}

#[test]
#[cfg(feature = "discord")]
fn choosing_people_who_share_a_group_already_offers_it() {
    use backcord_discord::service::Conversation;
    let group = Conversation {
        id: "50".into(),
        name: "Trio".into(),
        group: true,
        people: 3,
        recipients: vec!["2".into(), "4".into()],
        ..Default::default()
    };
    let mut app = discord_dms(vec![group]);
    app.dispatch(Action::SelectRoom("discord:@me:30".into()));
    app.dispatch(Action::OpenAddPeople);
    let same = |app: &Application| app.state.add_people.as_ref().unwrap().same.clone();
    app.dispatch(Action::ChoosePerson("4".into()));
    assert_eq!(
        same(&app),
        Some(("discord:@me:50".into(), "Trio".into())),
        "Annie's DM with Cara added is that group"
    );
    app.dispatch(Action::ChoosePerson("3".into()));
    assert_eq!(same(&app), None, "Ben isn't in it");
}

#[test]
#[cfg(feature = "discord")]
fn leaving_a_group_says_how_many_in_it_are_blocked() {
    use backcord_discord::service::Conversation;
    let group = Conversation {
        id: "50".into(),
        name: "Trio".into(),
        group: true,
        people: 3,
        recipients: vec!["2".into(), "9".into()],
        ..Default::default()
    };
    let mut app = discord_dms(vec![group]);
    app.state.discord_blocked.push(chat::Blocked {
        id: "9".into(),
        name: "Mallory".into(),
        username: None,
        avatar: None,
    });
    app.dispatch(Action::AskLeaveGroup("discord:@me:50".into()));
    assert_eq!(app.state.leave.as_ref().unwrap().blocked, 1);
}

#[test]
#[cfg(feature = "discord")]
fn friend_suggestions_come_with_the_add_friend_page_and_leave_once_answered() {
    let mut app = discord_dms(vec![]);
    let asked = |effects: &[Effect]| {
        matches!(
            effects,
            [Effect::Backend(Command::Discord(
                DiscordCommand::FriendSuggestions
            ))]
        )
    };
    assert!(asked(&app.dispatch(Action::OpenAddFriend)));
    let person = |id: &str| chat::FriendSuggestion {
        id: id.into(),
        name: format!("Person {id}"),
        username: format!("person{id}"),
        avatar: String::new(),
        mutual_friends: 1,
        known_as: None,
    };
    app.apply(Event::FriendSuggestions(Ok(vec![person("7"), person("8")])));
    let answer = |user: &str, add| Action::AnswerSuggestion {
        user: user.into(),
        add,
    };
    assert!(matches!(
        app.dispatch(answer("7", true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AnswerSuggestion { user, add: true }))]
            if user == "7"
    ));
    assert!(app.dispatch(answer("7", false)).is_empty(), "one at a time");
    app.apply(Event::SuggestionAnswered {
        user: "7".into(),
        add: true,
        result: Err("no".into()),
    });
    let suggestions = |app: &Application| app.state.add_friend.clone().unwrap().suggestions;
    assert!(suggestions(&app).busy.is_empty() && suggestions(&app).error.is_some());
    app.dispatch(answer("7", false));
    app.apply(Event::SuggestionAnswered {
        user: "7".into(),
        add: false,
        result: Ok(()),
    });
    assert_eq!(suggestions(&app).people, Some(Ok(vec![person("8")])));
    assert!(suggestions(&app).error.is_none());
    // A failure to list them is asked for again.
    // The gateway's: someone new comes first, and one answered on another
    // device goes.
    app.apply(Event::FriendSuggested(person("9")));
    app.apply(Event::FriendSuggestionGone("8".into()));
    assert_eq!(suggestions(&app).people, Some(Ok(vec![person("9")])));
    app.apply(Event::FriendSuggestions(Err("no".into())));
    assert!(asked(&app.dispatch(Action::LoadFriendSuggestions)));
}

/// Alice's Discord DMs: one with Annie, and a group with Annie and Ben. Her
/// friends are Annie, Ben and Cara.
#[cfg(feature = "discord")]
fn discord_dms(extra: Vec<backcord_discord::service::Conversation>) -> Application {
    use backcord_discord::service::{Conversation, Friend, Snapshot, Status};
    let friend = |id: &str, name: &str| Friend {
        decoration: None,
        user_id: id.into(),
        name: name.into(),
        avatar: String::new(),
        nickname: None,
        since: None,
        presence: None,
        activity: None,
        activities: Default::default(),
    };
    let mut conversations = vec![
        Conversation {
            id: "30".into(),
            name: "Annie".into(),
            person: Some("2".into()),
            people: 2,
            ..Default::default()
        },
        Conversation {
            id: "31".into(),
            name: "Hikers".into(),
            group: true,
            people: 3,
            ..Default::default()
        },
    ];
    conversations.extend(extra);
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friends: vec!["2".into(), "3".into(), "4".into()].into(),
        friend_list: vec![
            friend("2", "Annie"),
            friend("3", "Ben"),
            friend("4", "Cara"),
        ]
        .into(),
        conversations: conversations.into_iter().map(Arc::new).collect(),
        ..Default::default()
    }));
    app
}

/// Close DMs unpinned every DM as it was pressed, those Discord then kept
/// too: a DM's pin goes once Discord closed it.
#[test]
#[cfg(feature = "discord")]
fn a_dm_keeps_its_pin_until_discord_closed_it() {
    use crate::application::{MassInput, MassKind, MassStep};
    let annie = "discord:@me:30".to_owned();
    let mut app = discord_dms(vec![]);
    app.state.pinned = vec![annie.clone()];
    app.dispatch(Action::MassActions(MassInput::Open));
    let close = || Action::MassActions(MassInput::Run(MassKind::CloseDms));
    assert!(app.dispatch(close()).is_empty(), "asks first");
    assert!(matches!(
        app.dispatch(close()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Mass { steps }))]
            if *steps == [MassStep::CloseDm(annie.clone())]
    ));
    let removed = |result| Event::Removed {
        place: annie.clone(),
        result,
    };
    app.apply(removed(Err("no".into())));
    assert_eq!(app.state.pinned, std::slice::from_ref(&annie));
    app.apply(removed(Ok(())));
    assert!(app.state.pinned.is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn leaving_a_group_dm_asks_first_and_may_tell_no_one() {
    use MenuChoice::*;
    let mut app = discord_dms(vec![]);
    let group = "discord:@me:31".to_owned();
    // After muting, as in Discord's menu; a one-to-one DM closes instead.
    assert_eq!(
        app.state.menu_choices(&group),
        [Pin, Call, Mute, EditGroup, LeaveGroup, CopyLink, CopyId]
    );
    assert!(
        !app.state
            .menu_choices("discord:@me:30")
            .contains(&LeaveGroup)
    );
    assert!(
        app.dispatch(Action::AskLeaveGroup("discord:@me:30".into()))
            .is_empty()
            && app.state.leave.is_none()
    );

    app.dispatch(Action::SelectRoom(group.clone()));
    assert!(
        app.dispatch(Action::AskLeaveGroup(group.clone()))
            .is_empty()
    );
    let dialog = app.state.leave.clone().unwrap();
    assert_eq!(
        (dialog.place.as_str(), dialog.name.as_str()),
        (group.as_str(), "Hikers")
    );
    assert!(
        dialog.group && !dialog.silent,
        "telling the others, unless ticked"
    );
    app.dispatch(Action::ToggleSilentLeave);
    assert!(app.state.leave.as_ref().unwrap().silent);
    assert!(matches!(
        app.dispatch(Action::Leave).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::LeaveGroup { room, silent: true }))]
            if *room == group
    ));
    app.dispatch(Action::ToggleSilentLeave);
    assert!(
        app.state.leave.as_ref().unwrap().silent,
        "not while it's leaving"
    );
    app.apply(Event::Left {
        place: group.clone(),
        result: Err("Couldn't leave the group: no".into()),
    });
    let dialog = app.state.leave.clone().unwrap();
    assert!(!dialog.leaving && dialog.silent);
    assert_eq!(
        dialog.error.as_deref(),
        Some("Couldn't leave the group: no")
    );
    app.dispatch(Action::Leave);
    app.apply(Event::Left {
        place: group.clone(),
        result: Ok(()),
    });
    assert!(app.state.leave.is_none());
    // Its CHANNEL_DELETE takes it out of the DM list, and off the screen.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.conversations.retain(|known| known.id != "31");
    app.apply(discord_event(snapshot));
    assert!(app.state.rooms.iter().all(|room| room.id != group));
    assert_ne!(app.state.selected.as_deref(), Some(group.as_str()));

    // Discord takes it only while connected.
    let mut app = discord_dms(vec![]);
    app.state.discord_online = false;
    assert!(!app.state.menu_choices(&group).contains(&LeaveGroup));
}

#[test]
#[cfg(feature = "discord")]
fn a_group_owner_removes_others_or_makes_them_owner_asking_first() {
    use MenuChoice::{MakeGroupOwner, RemoveFromGroup};
    let crew = |owner: &str| backcord_discord::service::Conversation {
        id: "32".into(),
        name: "Crew".into(),
        group: true,
        people: 3,
        recipients: vec!["2".into(), "3".into()],
        owner: Some(owner.into()),
        ..Default::default()
    };
    let group = "discord:@me:32".to_owned();
    let mut app = discord_dms(vec![crew("1")]);
    app.dispatch(Action::SelectRoom(group.clone()));
    // On another of its people, in the member list's menu and the call's.
    let menu = app.person_choices("3");
    let at = |choice| menu.iter().position(|known| *known == choice);
    assert!(
        at(RemoveFromGroup).unwrap() + 1 == at(MakeGroupOwner).unwrap(),
        "{menu:?}"
    );
    assert_eq!(
        app.voice_person_choices(&group, "3"),
        [RemoveFromGroup, MakeGroupOwner]
    );
    // Never on this account, nor on someone not in the group.
    for user in ["1", "4"] {
        let menu = app.person_choices(user);
        assert!(
            !menu.contains(&RemoveFromGroup) && !menu.contains(&MakeGroupOwner),
            "{user}"
        );
        assert!(app.voice_person_choices(&group, user).is_empty(), "{user}");
    }
    // Nor in a group someone else made.
    assert!(app.voice_person_choices("discord:@me:31", "3").is_empty());

    // Removing asks first, then waits for Discord's answer.
    assert!(
        app.dispatch(Action::AskGroupMember {
            room: group.clone(),
            user: "3".into(),
            remove: true,
        })
        .is_empty()
    );
    let dialog = app.state.group_member.clone().unwrap();
    assert!(dialog.remove && !dialog.sending);
    assert_eq!(
        (
            dialog.room.as_str(),
            dialog.user.as_str(),
            dialog.group.as_str()
        ),
        (group.as_str(), "3", "Crew")
    );
    assert!(matches!(
        app.dispatch(Action::AnswerGroupMember).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::RemoveFromGroup { room, user }))]
            if *room == group && user == "3"
    ));
    assert!(app.dispatch(Action::AnswerGroupMember).is_empty(), "once");
    app.apply(Event::GroupMemberChanged {
        room: group.clone(),
        user: "3".into(),
        result: Err("Couldn't remove them from the group: no".into()),
    });
    let dialog = app.state.group_member.clone().unwrap();
    assert!(!dialog.sending);
    assert_eq!(
        dialog.error.as_deref(),
        Some("Couldn't remove them from the group: no")
    );
    app.dispatch(Action::CloseGroupMember);
    assert!(app.state.group_member.is_none());

    // Making them owner asks too.
    app.dispatch(Action::AskGroupMember {
        room: group.clone(),
        user: "2".into(),
        remove: false,
    });
    assert!(!app.state.group_member.as_ref().unwrap().remove);
    assert!(matches!(
        app.dispatch(Action::AnswerGroupMember).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::MakeGroupOwner { room, user }))]
            if *room == group && user == "2"
    ));
    app.apply(Event::GroupMemberChanged {
        room: group.clone(),
        user: "2".into(),
        result: Ok(()),
    });
    assert!(app.state.group_member.is_none());

    // Someone who doesn't own the group is offered neither, nor asked.
    let mut app = discord_dms(vec![crew("2")]);
    app.dispatch(Action::SelectRoom(group.clone()));
    let menu = app.person_choices("3");
    assert!(!menu.contains(&RemoveFromGroup) && !menu.contains(&MakeGroupOwner));
    assert!(app.voice_person_choices(&group, "3").is_empty());
    app.dispatch(Action::AskGroupMember {
        room: group.clone(),
        user: "3".into(),
        remove: true,
    });
    assert!(app.state.group_member.is_none());

    // Discord takes them only while connected.
    let mut app = discord_dms(vec![crew("1")]);
    app.state.discord_online = false;
    assert!(app.voice_person_choices(&group, "3").is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn edit_group_renames_a_group_and_gives_it_the_icon_chosen() {
    use crate::application::ChannelAsk;
    let mut app = discord_dms(vec![]);
    let group = "discord:@me:31".to_owned();
    app.dispatch(Action::AskChannel(ChannelAsk::Group(group.clone())));
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert_eq!(dialog.ask, ChannelAsk::Group(group.clone()));
    assert_eq!(dialog.settings.unwrap().name, "Hikers", "its name as it is");
    app.dispatch(Action::GroupIcon(Some("/pictures/trail.png".into())));
    let saved = app.dispatch(Action::SaveChannel {
        kind: crate::chat::ChannelKind::Text,
        settings: crate::chat::ChannelSettings {
            name: "  Trail Crew ".into(),
            ..Default::default()
        },
    });
    assert!(
        matches!(
            saved.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::EditGroup { room, name, icon }))]
                if *room == group && name.as_deref() == Some("Trail Crew") && icon.as_deref() == Some("/pictures/trail.png")
        ),
        "named as written, not as a channel"
    );
    app.apply(Event::ChannelSaved(Ok(None)));
    assert!(app.state.channel_dialog.is_none());
    // Its name left as the dialog showed it isn't sent, so a group without
    // one doesn't take its members' names as its own.
    app.dispatch(Action::AskChannel(ChannelAsk::Group(group)));
    let saved = app.dispatch(Action::SaveChannel {
        kind: crate::chat::ChannelKind::Text,
        settings: crate::chat::ChannelSettings {
            name: "Hikers".into(),
            ..Default::default()
        },
    });
    assert!(matches!(
        saved.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::EditGroup { name: None, .. }
        ))]
    ));
    app.apply(Event::ChannelSaved(Ok(None)));
    // Remove Icon takes it away with an empty path.
    app.dispatch(Action::AskChannel(ChannelAsk::Group(
        "discord:@me:31".into(),
    )));
    app.dispatch(Action::GroupIcon(Some(String::new())));
    let saved = app.dispatch(Action::SaveChannel {
        kind: crate::chat::ChannelKind::Text,
        settings: crate::chat::ChannelSettings {
            name: "Hikers".into(),
            ..Default::default()
        },
    });
    assert!(matches!(
        saved.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::EditGroup { name: None, icon: Some(icon), .. }
        ))] if icon.is_empty()
    ));
    app.apply(Event::ChannelSaved(Ok(None)));
    // A one-to-one DM has none.
    assert!(
        app.dispatch(Action::AskChannel(ChannelAsk::Group(
            "discord:@me:30".into()
        )))
        .is_empty()
            && app.state.channel_dialog.is_none()
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_dms_pins_load_when_shown_and_close_with_the_conversation() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    assert!(app.state.conversation_that(|can| can.pins).is_some());
    assert!(matches!(
        app.dispatch(Action::ShowPins(true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Pins { room }))] if *room == dm
    ));
    assert_eq!(
        app.state.pins.as_ref().unwrap().messages,
        None,
        "on their way"
    );
    app.apply(Event::Pins {
        room: "discord:@me:31".into(),
        result: Ok(vec![]),
    });
    assert_eq!(
        app.state.pins.as_ref().unwrap().messages,
        None,
        "another DM's pins don't show"
    );
    app.apply(Event::Pins {
        room: dm,
        result: Ok(vec![message("d:9", false)]),
    });
    let pinned = app.state.pins.as_ref().unwrap().messages.clone();
    assert_eq!(pinned.unwrap().unwrap()[0].item, "d:9");
    // One unpinned meanwhile doesn't come back with the pages after.
    app.state.pins.as_mut().unwrap().unpinned = vec!["d:9".into()];
    app.apply(Event::Pins {
        room: "discord:@me:30".into(),
        result: Ok(vec![message("d:9", false), message("d:8", false)]),
    });
    let pinned = app.state.pins.as_ref().unwrap().messages.clone();
    let pinned = pinned.unwrap().unwrap();
    assert_eq!((pinned.len(), pinned[0].item.as_str()), (1, "d:8"));
    // Discord refused: it's back, first as it was.
    app.apply(Event::UnpinRefused {
        room: "discord:@me:30".into(),
        item: "d:9".into(),
    });
    let pinned = app.state.pins.as_ref().unwrap().messages.clone();
    let pinned = pinned.unwrap().unwrap();
    assert_eq!((pinned.len(), pinned[0].item.as_str()), (2, "d:9"));

    app.dispatch(Action::ShowPins(false));
    assert!(app.state.pins.is_none());
    app.dispatch(Action::ShowPins(true));
    app.dispatch(Action::SelectRoom("discord:@me:31".into()));
    assert!(app.state.pins.is_none(), "another conversation closes them");
    // Once no answer can come, they say so rather than load for good.
    app.dispatch(Action::ShowPins(true));
    app.stopped();
    assert_eq!(
        app.state.pins.as_ref().unwrap().messages,
        Some(Err(STOPPED.into()))
    );
}

/// Pins opened again show at once as they were, then as Discord says; a
/// refusal takes them away, and App Lock lets go of them.
#[test]
#[cfg(feature = "discord")]
fn pins_opened_again_show_at_once_until_discord_answers() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    let came = |result: Result<Vec<ChatMessage>, String>| Event::Pins {
        room: "discord:@me:30".into(),
        result,
    };
    let listed = |app: &Application| {
        let pins = app.state.pins.as_ref().expect("open");
        pins.messages.clone().map(|pinned| {
            pinned.map(|pinned| {
                let items = pinned.into_iter().map(|message| message.item);
                items.collect::<Vec<String>>()
            })
        })
    };
    let items = |items: &[&str]| Some(Ok(items.iter().map(|&item| item.to_owned()).collect()));
    let again = |app: &mut Application| {
        app.dispatch(Action::ShowPins(false));
        let effects = app.dispatch(Action::ShowPins(true));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::Pins { .. }
            ))]
        ));
    };
    app.dispatch(Action::ShowPins(true));
    assert_eq!(listed(&app), None);
    app.apply(came(Ok(vec![message("d:9", false), message("d:8", false)])));
    again(&mut app);
    assert_eq!(listed(&app), items(&["d:9", "d:8"]));
    app.apply(came(Ok(vec![message("d:8", false)])));
    assert_eq!(listed(&app), items(&["d:8"]));
    // Another conversation's never show here.
    app.dispatch(Action::SelectRoom("discord:@me:31".into()));
    app.dispatch(Action::ShowPins(true));
    assert_eq!(listed(&app), None);
    app.dispatch(Action::SelectRoom(dm));
    app.dispatch(Action::ShowPins(true));
    assert_eq!(listed(&app), items(&["d:8"]));
    app.apply(came(Err("busy".into())));
    assert_eq!(listed(&app), Some(Err("busy".into())));
    again(&mut app);
    assert_eq!(listed(&app), None, "refused, they aren't kept");
    app.apply(came(Ok(vec![message("d:8", false)])));
    app.dispatch(Action::ShowPins(false));
    app.forget_put_aside();
    app.dispatch(Action::ShowPins(true));
    assert_eq!(listed(&app), None);
    // No answer can come: they say so, as those on their way do.
    app.apply(came(Ok(vec![message("d:8", false)])));
    again(&mut app);
    app.stopped();
    assert_eq!(listed(&app), Some(Err(STOPPED.into())));
}

/// A page of results seen a moment ago shows at once, then as Discord has
/// it now; another order starts anew.
#[test]
#[cfg(feature = "discord")]
fn a_page_of_results_seen_shows_again_at_once() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    app.dispatch(Action::Search("trip".into()));
    let found = |page: u32, from: u32| Event::Found {
        place: dm.clone(),
        query: "trip".into(),
        sort: chat::SearchSort::Newest,
        offset: page * 25,
        result: Ok(chat::Searched::Page {
            total: 75,
            hits: (from..from + 25)
                .map(|n| chat::SearchHit {
                    room: dm.clone(),
                    message: message(&format!("d:{n}"), false),
                    thread: None,
                })
                .collect(),
            words: "trip".into(),
            indexing_older: false,
        }),
    };
    let first = |app: &Application| {
        let search = app.state.search.as_ref().expect("a search");
        (search.results[0].message.item.clone(), search.loading)
    };
    app.apply(found(0, 100));
    app.dispatch(Action::SearchPage(1));
    assert_eq!(
        first(&app),
        ("d:100".into(), true),
        "till the new one comes"
    );
    app.apply(found(1, 200));
    assert_eq!(app.dispatch(Action::SearchPage(0)).len(), 1, "asked again");
    assert_eq!(first(&app), ("d:100".into(), true), "as it was seen");
    app.apply(found(0, 101));
    assert_eq!(first(&app), ("d:101".into(), false), "as it is now");
    app.dispatch(Action::SearchPage(1));
    assert_eq!(first(&app), ("d:200".into(), true));
    app.apply(found(1, 200));
    // Another order, or App Lock: none of those seen are its pages.
    app.forget_put_aside();
    app.dispatch(Action::SearchPage(0));
    assert_eq!(first(&app), ("d:200".into(), true));
    app.apply(found(0, 101));
    app.dispatch(Action::SearchSort(chat::SearchSort::Oldest));
    let search = app.state.search.as_ref().expect("a search");
    assert!(search.seen.is_empty() && search.results_of.is_none());
}

/// Search on This PC: what this computer has shows until Discord's page
/// comes, and stays when it doesn't; an older search's never does.
#[test]
#[cfg(feature = "discord")]
fn what_this_computer_has_shows_until_discords_results_come() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    let hit = |n: u32| chat::SearchHit {
        room: "discord:@me:30".into(),
        message: message(&format!("d:{n}"), false),
        thread: None,
    };
    let kept = |query: &str, hits: Vec<chat::SearchHit>| Event::FoundKept {
        place: "discord:@me:30".into(),
        query: query.into(),
        sort: chat::SearchSort::Newest,
        total: hits.len() as u32,
        hits,
        words: "trip".into(),
        files: chat::FilesFound::default(),
    };
    let found = |result| Event::Found {
        place: "discord:@me:30".into(),
        query: "trip".into(),
        sort: chat::SearchSort::Newest,
        offset: 0,
        result,
    };
    app.dispatch(Action::Search("trip".into()));
    let search = app.state.search.as_ref().unwrap();
    assert!(!search.shows_kept(), "not asked");
    assert!(matches!(
        app.dispatch(Action::SearchKept(vec![dm.clone()])).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SearchKept { place, query, rooms, .. }))]
            if *place == dm && query == "trip" && *rooms == [dm.clone()]
    ));
    assert!(
        app.dispatch(Action::SearchKept(vec![dm.clone()]))
            .is_empty(),
        "once a search"
    );
    app.apply(kept("old", vec![hit(1)]));
    assert!(app.state.search.as_ref().unwrap().kept.hits.is_empty());
    app.apply(kept("trip", vec![hit(1), hit(2)]));
    let search = app.state.search.as_ref().unwrap();
    assert!(search.shows_kept() && !search.kept.loading);
    assert_eq!((search.kept.total, search.kept.hits.len()), (2, 2));
    // Offline: Discord's answer is an error, and what's here stays.
    app.apply(found(Err("offline".into())));
    assert!(app.state.search.as_ref().unwrap().shows_kept());

    // Asked again, Discord's page takes its place.
    app.dispatch(Action::Search("trip".into()));
    app.dispatch(Action::SearchKept(vec![dm]));
    app.apply(found(Ok(chat::Searched::Page {
        total: 1,
        hits: vec![hit(9)],
        words: "trip".into(),
        indexing_older: false,
    })));
    app.apply(kept("trip", vec![hit(1)]));
    let search = app.state.search.as_ref().unwrap();
    assert!(!search.shows_kept());
    assert!(search.kept.hits.is_empty(), "too late");
    // With no room that may show, nothing is looked through.
    app.dispatch(Action::Search("plans".into()));
    assert!(app.dispatch(Action::SearchKept(vec![])).is_empty());
}

/// Search Inside Files: the previews open go with the search, and what's in
/// files stays beside Discord's results, whichever comes first.
#[test]
#[cfg(feature = "discord")]
fn what_files_here_have_stays_beside_discords_results() {
    use crate::application::FilePreview;
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    let preview = |text: &str| FilePreview::Shown(text.into(), false);
    let previews = &mut app.state.file_previews;
    previews.insert("d:1/2".into(), preview("the trip"));
    previews.insert("d:3/0".into(), FilePreview::Loading);
    let asks = |app: &mut Application| {
        app.dispatch(Action::Search("trip".into()));
        let effects = app.dispatch(Action::SearchKept(vec![dm.clone()]));
        let [Effect::Backend(Command::Discord(DiscordCommand::SearchKept { previews, .. }))] =
            effects.as_slice()
        else {
            panic!("it looks here");
        };
        previews.clone()
    };
    let hit = |n: u32| chat::SearchHit {
        room: "discord:@me:30".into(),
        message: message(&format!("d:{n}"), false),
        thread: None,
    };
    let kept = || Event::FoundKept {
        place: "discord:@me:30".into(),
        query: "trip".into(),
        sort: chat::SearchSort::Newest,
        total: 1,
        hits: vec![hit(2)],
        words: "trip".into(),
        files: chat::FilesFound {
            total: 1,
            hits: vec![chat::FileHit {
                hit: hit(1),
                name: "notes.txt".into(),
                line: "the trip".into(),
            }],
        },
    };
    let page = || Event::Found {
        place: "discord:@me:30".into(),
        query: "trip".into(),
        sort: chat::SearchSort::Newest,
        offset: 0,
        result: Ok(chat::Searched::Page {
            total: 1,
            hits: vec![hit(9)],
            words: "trip".into(),
            indexing_older: false,
        }),
    };
    assert!(asks(&mut app).is_empty(), "off by itself");
    crate::extras::test_search_files_here(true);
    let previewed: Vec<(String, usize, Arc<str>)> = vec![("d:1".into(), 2, "the trip".into())];
    assert_eq!(asks(&mut app), previewed);
    // This computer's answer first, then Discord's.
    app.apply(kept());
    app.apply(page());
    let counts = |app: &Application| {
        let search = app.state.search.as_ref().unwrap();
        let kept = &search.kept;
        (search.results.len(), kept.hits.len(), kept.files.hits.len())
    };
    assert_eq!(counts(&app), (1, 0, 1));
    // The other way round.
    asks(&mut app);
    app.apply(page());
    assert_eq!(counts(&app), (1, 0, 0));
    app.apply(kept());
    assert_eq!(counts(&app), (1, 0, 1));
    crate::extras::test_search_files_here(false);
}

#[test]
#[cfg(feature = "discord")]
fn a_dm_search_loads_its_results_a_page_at_a_time() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm.clone()));
    assert!(matches!(
        app.dispatch(Action::Search("  trip ".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Search {
            place,
            query,
            sort: chat::SearchSort::Newest,
            offset: 0,
        }))] if *place == dm && query == "trip"
    ));
    let page = |from: u32, count: u32| -> Vec<chat::SearchHit> {
        (from..from + count)
            .map(|n| chat::SearchHit {
                room: dm.clone(),
                message: message(&format!("d:{n}"), false),
                thread: None,
            })
            .collect()
    };
    let found_in =
        |sort, query: &str, offset: u32, result: Result<(u32, Vec<chat::SearchHit>), String>| {
            Event::Found {
                place: dm.clone(),
                query: query.into(),
                sort,
                offset,
                result: result.map(|(total, hits)| chat::Searched::Page {
                    total,
                    hits,
                    words: "trip".into(),
                    indexing_older: false,
                }),
            }
        };
    let found = |query: &str, offset: u32, result| {
        found_in(chat::SearchSort::Newest, query, offset, result)
    };
    // While Discord indexes the DM, the search goes on, then shows that.
    let indexing = |again| Event::Found {
        place: dm.clone(),
        query: "trip".into(),
        sort: chat::SearchSort::Newest,
        offset: 0,
        result: Ok(chat::Searched::Indexing { again }),
    };
    app.apply(indexing(true));
    let search = app.state.search.as_ref().unwrap();
    assert!(search.indexing && search.loading);
    app.apply(found("old", 0, Ok((1, page(0, 1)))));
    assert!(
        app.state.search.as_ref().unwrap().results.is_empty(),
        "an earlier search's results don't show"
    );
    app.apply(found("trip", 0, Ok((30, page(0, 25)))));
    let search = app.state.search.as_ref().unwrap();
    assert!(!search.loading && !search.indexing);
    assert_eq!(
        (search.total, search.results.len(), search.pages()),
        (30, 25, 2)
    );
    assert_eq!(search.words, "trip");

    // Pages replace each other, one asked for at a time.
    assert!(matches!(
        app.dispatch(Action::SearchPage(1)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Search {
            offset: 25,
            ..
        }))]
    ));
    assert!(
        app.dispatch(Action::SearchPage(0)).is_empty(),
        "one page at a time"
    );
    app.apply(found("trip", 25, Err("Discord is busy.".into())));
    let search = app.state.search.as_ref().unwrap();
    assert_eq!(search.error.as_deref(), Some("Discord is busy."));
    app.dispatch(Action::SearchPage(1));
    app.apply(found("trip", 25, Ok((30, page(25, 5)))));
    // The page comes again with its pictures; an answer nobody waits for
    // changes nothing.
    let mut again = page(25, 5);
    again[0].message.body = "with its picture".into();
    app.apply(found("trip", 25, Ok((30, again))));
    app.apply(found("trip", 25, Ok((30, page(5, 5)))));
    app.apply(found("trip", 25, Err("late".into())));
    assert_eq!(
        app.state.search.as_ref().unwrap().results[0].message.body,
        "with its picture"
    );
    let search = app.state.search.as_ref().unwrap();
    assert_eq!((search.page, search.results.len()), (1, 5));
    assert!(search.error.is_none());
    assert!(
        app.dispatch(Action::SearchPage(2)).is_empty(),
        "no third page"
    );

    // Another order starts again from the first page; the same order does
    // nothing.
    assert!(
        app.dispatch(Action::SearchSort(chat::SearchSort::Newest))
            .is_empty()
    );
    assert!(matches!(
        app.dispatch(Action::SearchSort(chat::SearchSort::Oldest))
            .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Search {
            sort: chat::SearchSort::Oldest,
            offset: 0,
            ..
        }))]
    ));
    app.apply(found("trip", 0, Ok((30, page(0, 25)))));
    assert!(
        app.state.search.as_ref().unwrap().loading,
        "the newest page came late"
    );
    app.apply(found_in(
        chat::SearchSort::Oldest,
        "trip",
        0,
        Ok((30, page(5, 25))),
    ));
    let search = app.state.search.as_ref().unwrap();
    assert_eq!(
        (search.page, search.results[0].message.item.as_str()),
        (0, "d:5")
    );
    // A search from the box is the newest first again, and keeps its
    // count meanwhile only in the same order.
    app.dispatch(Action::Search("trip".into()));
    let search = app.state.search.as_ref().unwrap();
    assert_eq!((search.sort, search.total), (chat::SearchSort::Newest, 0));
    app.apply(found("trip", 0, Ok((30, page(0, 25)))));
    app.dispatch(Action::Search("trip".into()));
    assert_eq!(app.state.search.as_ref().unwrap().total, 30);
    app.dispatch(Action::ShowHiddenResults(true));
    assert!(app.state.search.as_ref().unwrap().show_hidden);

    // A box holding only keys asks nothing, so nothing changes, as in
    // Discord's.
    assert!(app.dispatch(Action::Search("from: has:".into())).is_empty());
    assert_eq!(app.state.search.as_ref().unwrap().query, "trip");
    app.dispatch(Action::Search(" ".into()));
    assert!(app.state.search.is_none(), "an empty search ends it");

    // Discord stopped being asked while it indexes: the search shows that.
    app.dispatch(Action::Search("trip".into()));
    app.apply(indexing(false));
    let search = app.state.search.as_ref().unwrap();
    assert!(search.indexing && !search.loading && search.results.is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn friends_added_to_a_dm_make_a_group_that_opens() {
    use backcord_discord::service::Conversation;
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::SelectRoom(dm));
    app.dispatch(Action::OpenAddPeople);
    let names = |app: &Application| -> Vec<String> {
        app.state
            .addable_friends()
            .iter()
            .map(|friend| friend.name.clone())
            .collect()
    };
    assert_eq!(names(&app), ["Ben", "Cara"], "Annie is here already");
    app.dispatch(Action::AddPeopleQuery("c".into()));
    assert_eq!(names(&app), ["Cara"]);
    assert!(
        app.dispatch(Action::AddPeople).is_empty(),
        "nobody is chosen"
    );
    app.dispatch(Action::ChoosePerson("4".into()));
    app.dispatch(Action::ChoosePerson("3".into()));
    app.dispatch(Action::ChoosePerson("3".into()));
    assert_eq!(app.state.add_people.as_ref().unwrap().chosen, ["4"]);
    assert!(matches!(
        app.dispatch(Action::AddPeople).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AddToGroup { room: None, users, ring: false }))]
            if users == &["2", "4"]
    ));
    app.dispatch(Action::ChoosePerson("3".into()));
    assert_eq!(
        app.state.add_people.as_ref().unwrap().chosen,
        ["4"],
        "the choice holds while adding"
    );

    // The group opens once Discord lists it.
    app.apply(Event::GroupChanged(Ok("discord:@me:50".into())));
    assert!(app.state.add_people.is_none());
    let group = Conversation {
        id: "50".into(),
        name: "Annie, Cara".into(),
        group: true,
        people: 3,
        ..Default::default()
    };
    let snapshot = discord_dms(vec![group]).discord.unwrap();
    app.apply(Event::Discord(snapshot));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:50"));
}

/// New message: friends ticked make a group DM that opens once it's listed,
/// one alone is messaged, and nobody but a friend is ticked.
#[test]
#[cfg(feature = "discord")]
fn friends_ticked_in_new_message_make_a_group() {
    use backcord_discord::service::Conversation;
    let mut app = discord_dms(vec![]);
    let contact = |id: &str, name: &str| Contact {
        id: id.into(),
        name: name.into(),
        avatar: None,
        detail: String::new(),
        discord: true,
    };
    app.dispatch(Action::OpenNewDm);
    assert!(app.dispatch(Action::StartTicked).is_empty(), "nobody yet");
    app.dispatch(Action::TickNewDm(contact("99", "Stranger")));
    app.dispatch(Action::TickNewDm(contact("3", "Ben")));
    let chosen = |app: &Application| -> Vec<String> {
        let new_dm = app.state.new_dm.as_ref().expect("open");
        new_dm.chosen.iter().map(|one| one.id.clone()).collect()
    };
    assert_eq!(chosen(&app), ["3"], "groups are of friends");
    assert!(matches!(
        app.dispatch(Action::StartTicked).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "3"
    ));
    app.apply(Event::DmStarted(Err("no".into())));
    app.dispatch(Action::TickNewDm(contact("4", "Cara")));
    assert!(matches!(
        app.dispatch(Action::StartTicked).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AddToGroup { room: None, users, ring: false }))]
            if users == &["3", "4"]
    ));
    app.dispatch(Action::TickNewDm(contact("4", "Cara")));
    assert_eq!(chosen(&app), ["3", "4"], "the choice holds meanwhile");
    app.apply(Event::GroupChanged(Err("Discord said no.".into())));
    let new_dm = app.state.new_dm.as_ref().expect("still open");
    assert!(!new_dm.starting);
    assert_eq!(new_dm.error.as_deref(), Some("Discord said no."));
    app.dispatch(Action::StartTicked);
    app.apply(Event::GroupChanged(Ok("discord:@me:51".into())));
    assert!(app.state.new_dm.is_none());
    let group = Conversation {
        id: "51".into(),
        name: "Ben, Cara".into(),
        group: true,
        people: 3,
        ..Default::default()
    };
    let snapshot = discord_dms(vec![group]).discord.unwrap();
    app.apply(Event::Discord(snapshot));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:51"));
}

#[test]
#[cfg(feature = "discord")]
fn friends_added_to_a_group_fill_it_to_ten() {
    let mut app = discord_dms(vec![]);
    let group = "discord:@me:31".to_owned();
    app.dispatch(Action::SelectRoom(group.clone()));
    assert_eq!(app.state.group_room(), 7, "three of ten are there");
    app.dispatch(Action::OpenAddPeople);
    // The answer to a friend added elsewhere, from their menu, isn't its own.
    app.apply(Event::GroupChanged(Ok("discord:@me:34".into())));
    assert!(app.state.add_people.is_some());
    app.apply(Event::GroupChanged(Err("Could not add them: no.".into())));
    assert_eq!(app.state.add_people.as_ref().unwrap().error, None);
    assert!(app.state.notice.is_some());
    app.dispatch(Action::ChoosePerson("4".into()));
    assert!(matches!(
        app.dispatch(Action::AddPeople).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AddToGroup { room: Some(room), users, ring: false }))]
            if *room == group && users == &["4"]
    ));
    app.apply(Event::GroupChanged(Err("Could not add them: no.".into())));
    let picker = app.state.add_people.as_ref().unwrap();
    assert!(!picker.adding);
    assert_eq!(picker.error.as_deref(), Some("Could not add them: no."));
    app.dispatch(Action::AddPeople);
    app.apply(Event::GroupChanged(Ok(group.clone())));
    assert!(app.state.add_people.is_none());
    assert_eq!(
        app.state.selected.as_ref(),
        Some(&group),
        "the group stays open"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_friend_is_added_to_a_group_from_their_dm_and_rung_for_its_call() {
    use backcord_discord::service::Conversation;
    let group = |id: &str, name: &str, recipients: &[&str], people: usize| Conversation {
        id: id.into(),
        name: name.into(),
        group: true,
        people,
        recipients: recipients.iter().map(|&id| id.to_owned()).collect(),
        ..Default::default()
    };
    let mut app = discord_dms(vec![
        group("32", "With Annie", &["2", "3"], 3),
        group("33", "Full", &["3"], GROUP_LIMIT),
        group("34", "Calling", &["3"], 2),
    ]);
    assert!(
        app.menu_choices("discord:@me:30")
            .contains(&MenuChoice::AddToGroup)
    );
    assert_eq!(app.group_people("discord:@me:32"), ["2", "3"]);
    assert!(app.group_people("discord:@me:30").is_empty(), "a DM");
    let rooms = |app: &Application, user: &str| -> Vec<(String, bool)> {
        app.group_choices(user)
            .into_iter()
            .map(|group| (group.room, group.in_call))
            .collect()
    };
    assert_eq!(
        rooms(&app, "2"),
        [
            ("discord:@me:31".to_owned(), false),
            ("discord:@me:34".to_owned(), false)
        ],
        "not a group they're in, nor a full one"
    );
    assert!(rooms(&app, "9").is_empty(), "only friends");

    // In the group's call, it comes first, and adding them rings them.
    app.state.voice.room = Some("discord:@me:34".into());
    app.state.voice.phase = Phase::Connected;
    assert_eq!(rooms(&app, "2")[0], ("discord:@me:34".to_owned(), true));
    assert!(matches!(
        app.dispatch(Action::AddToGroup { user: "2".into(), room: "discord:@me:34".into() }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AddToGroup { room: Some(room), users, ring: true }))]
            if room == "discord:@me:34" && users == &["2"]
    ));
    assert!(matches!(
        app.dispatch(Action::AddToGroup {
            user: "2".into(),
            room: "discord:@me:31".into()
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::AddToGroup { ring: false, .. }
        ))]
    ));
    assert!(
        app.dispatch(Action::AddToGroup {
            user: "2".into(),
            room: "discord:@me:32".into()
        })
        .is_empty(),
        "they're in it already"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_dm_search_closes_in_another_dm() {
    let mut app = discord_dms(vec![]);
    app.dispatch(Action::SelectRoom("discord:@me:30".into()));
    app.dispatch(Action::Search("trip".into()));
    assert_eq!(app.state.search_place().as_deref(), Some("discord:@me:30"));
    app.dispatch(Action::SelectRoom("discord:@me:31".into()));
    assert!(app.state.search.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn cancella_tutto_asks_first_counts_and_stops() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    assert!(app.state.may_delete_all(&dm));
    assert!(
        app.dispatch(Action::DeleteAll).is_empty(),
        "nothing asked yet"
    );

    app.dispatch(Action::AskDeleteAll(dm.clone()));
    let dialog = app.state.delete_all.clone().unwrap();
    assert_eq!(dialog.place, dm);
    assert!(!dialog.server);
    app.dispatch(Action::CloseDeleteAll);
    assert!(app.state.delete_all.is_none());

    app.dispatch(Action::AskDeleteAll(dm.clone()));
    assert!(matches!(
        app.dispatch(Action::DeleteAll).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DeleteAll { place }))] if *place == dm
    ));
    assert!(app.state.delete_all.is_none());
    assert!(
        app.dispatch(Action::AskDeleteAll(dm.clone())).is_empty() && app.state.delete_all.is_none(),
        "one at a time in each place"
    );

    app.apply(Event::DeletedAll {
        place: dm.clone(),
        deleted: 3,
        ended: false,
        error: None,
    });
    assert_eq!(app.state.deleting_all(&dm).unwrap().deleted, 3);
    assert!(app.state.notice.as_deref().unwrap().contains("3 messages"));
    assert!(matches!(
        app.dispatch(Action::StopDeleteAll(dm.clone())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::StopDeleteAll { place }))] if *place == dm
    ));
    assert!(
        app.dispatch(Action::StopDeleteAll(dm.clone())).is_empty(),
        "asked once"
    );
    app.apply(Event::DeletedAll {
        place: dm.clone(),
        deleted: 4,
        ended: true,
        error: None,
    });
    assert!(app.state.deleting_all(&dm).is_none());
    assert!(
        app.state
            .notice
            .as_deref()
            .unwrap()
            .contains("stopped: 4 messages")
    );

    // An error ends it, keeping the count so far.
    app.dispatch(Action::AskDeleteAll(dm.clone()));
    app.dispatch(Action::DeleteAll);
    app.apply(Event::DeletedAll {
        place: dm.clone(),
        deleted: 2,
        ended: false,
        error: None,
    });
    app.apply(Event::DeletedAll {
        place: dm.clone(),
        deleted: 0,
        ended: true,
        error: Some("no".into()),
    });
    assert!(app.state.deleting_all(&dm).is_none());
    assert!(
        app.state
            .notice
            .as_deref()
            .unwrap()
            .contains("after 2 messages: no")
    );

    // The backend stopping ends it: no word of it can come.
    app.dispatch(Action::AskDeleteAll(dm.clone()));
    app.dispatch(Action::DeleteAll);
    assert!(app.state.deleting_all(&dm).is_some());
    app.stopped();
    assert!(app.state.deleting_all(&dm).is_none());

    // Discord takes it only while connected.
    app.state.discord_online = false;
    assert!(!app.state.may_delete_all(&dm));
}

/// Delete all DMs: every chat once, the open ones, the package's, then the
/// people without an open DM; one run at a time, and an account that goes
/// stops it but keeps the chats left.
#[test]
#[cfg(feature = "discord")]
fn delete_all_dms_goes_through_every_chat_once() {
    let mut app = discord_dms(vec![]);
    app.state.discord_user = Some("1".into());
    let blocked = |id: &str, name: &str| chat::Blocked {
        id: id.into(),
        name: name.into(),
        username: None,
        avatar: None,
    };
    app.state.discord_blocked = vec![blocked("77", "Mallory"), blocked("78", "Trudy")];
    app.dispatch(Action::MassActions(MassInput::Open));
    let dm = |channel: &str, people: &[&str]| crate::data_package::PackageDm {
        channel: channel.into(),
        people: people.iter().map(|id| (*id).to_owned()).collect(),
    };
    app.dispatch(Action::MassActions(MassInput::Package(vec![
        dm("30", &["1", "2"]),
        dm("90", &["1", "78"]),
    ])));
    // Leaving Bulk Actions doesn't lose the package, and stops its search.
    app.dispatch(Action::MassActions(MassInput::Query("hi".into())));
    app.dispatch(Action::MassActions(MassInput::Search));
    assert!(matches!(
        app.dispatch(Action::MassActions(MassInput::Close))
            .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::StopMass))]
    ));
    let targets = app.state.wipe_targets();
    let count = |target: WipeTarget| targets.iter().filter(|other| **other == target).count();
    assert_eq!(count(WipeTarget::Channel("30".into())), 1, "{targets:?}");
    assert_eq!(count(WipeTarget::Channel("31".into())), 1, "a group too");
    assert_eq!(count(WipeTarget::Channel("90".into())), 1, "the package's");
    assert_eq!(count(WipeTarget::User("77".into())), 1, "blocked");
    assert_eq!(count(WipeTarget::User("2".into())), 0, "Annie's DM is open");
    assert_eq!(count(WipeTarget::User("78".into())), 0, "the package's DM");

    let effects = app.dispatch(Action::WipeDms(WipeInput::Start));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::WipeDms(queue)))]
            if queue.user == "1" && queue.total == targets.len() && queue.left == targets
    ));
    assert!(
        app.dispatch(Action::WipeDms(WipeInput::Start)).is_empty(),
        "one at a time"
    );
    assert!(matches!(
        app.dispatch(Action::WipeDms(WipeInput::Stop)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopWipeDms { user, keep: false }
        ))] if user == "1"
    ));
    assert!(
        app.dispatch(Action::WipeDms(WipeInput::Stop)).is_empty(),
        "asked once"
    );
    // Another run's end, late, isn't this one's.
    app.apply(Event::WipedDms(WipeReport {
        ended: true,
        ..WipeReport::default()
    }));
    assert!(app.state.wipe_dms.as_ref().unwrap().running());
    app.apply(Event::WipedDms(WipeReport {
        run: app.state.wipe_dms.as_ref().unwrap().run,
        total: targets.len(),
        done: 1,
        deleted: 5,
        missed: vec![
            WipeTarget::User("77".into()),
            WipeTarget::Channel("90".into()),
        ],
        ended: true,
        ..WipeReport::default()
    }));
    let wipe = app.state.wipe_dms.clone().unwrap();
    assert!(!wipe.running());
    assert_eq!(wipe.deleted, 5);
    assert_eq!(wipe.missed, ["Mallory", "90"]);

    // The backend stopping pauses it, which can be cancelled; signing out
    // keeps what's left.
    app.dispatch(Action::WipeDms(WipeInput::Start));
    app.stopped();
    assert!(app.state.wipe_dms.as_ref().unwrap().paused());
    assert!(matches!(
        app.dispatch(Action::WipeDms(WipeInput::Stop)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopWipeDms { keep: false, .. }
        ))]
    ));
    assert!(app.state.wipe_dms.is_none());
    app.state.discord_online = true;
    app.dispatch(Action::WipeDms(WipeInput::Start));
    assert!(app.state.wipe_dms.as_ref().unwrap().running());
    assert!(app.stop_every_deletion().iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::StopWipeDms {
            keep: true,
            ..
        }))
    )));
    assert!(app.state.wipe_dms.is_none());
    assert_eq!(
        app.wipe_asked, app.state.discord_user,
        "the account's last snapshots don't start it again"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_group_invite_link_is_made_once_and_lasts_a_day() {
    let mut app = discord_dms(vec![]);
    let group = "discord:@me:31".to_owned();
    app.dispatch(Action::SelectRoom(group.clone()));
    app.dispatch(Action::OpenAddPeople);
    assert!(matches!(
        app.dispatch(Action::GroupInviteLink).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateInvite {
            room, max_age: 86_400, max_uses: 0, temporary: false, guest: false, ..
        }))] if *room == group
    ));
    assert!(
        app.dispatch(Action::GroupInviteLink).is_empty(),
        "one at a time"
    );
    app.apply(Event::InviteMade {
        room: group,
        ask: 0,
        result: Ok("abc".into()),
    });
    let picker = app.state.add_people.as_ref().unwrap();
    assert_eq!(picker.link.as_deref(), Some("https://discord.gg/abc"));
    assert!(!picker.making_link);
    assert!(app.dispatch(Action::GroupInviteLink).is_empty(), "made");
}

#[test]
#[cfg(feature = "discord")]
fn a_dm_is_quiet_from_its_last_message_or_from_when_it_was_made() {
    use backcord_discord::service::Conversation;
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let now = crate::clock::now_ms();
    let snowflake = |days: u64| (now - days * DAY - 1_420_070_400_000) << 22;
    let dm = |id: u64, last_message: u64| Conversation {
        id: id.to_string(),
        last_message,
        ..Default::default()
    };
    let (old, new) = (snowflake(400), snowflake(5));
    let app = discord_dms(vec![
        dm(old, snowflake(100)),
        dm(old + 1, snowflake(10)),
        dm(old + 2, 0),
        dm(new, 0),
    ]);
    let quiet = app.dms_quiet_since(now - 90 * DAY);
    // 30 and 31, `discord_dms`' own, have no message either, and ids of
    // Discord's first day.
    let expected = [30, 31, old, old + 2].map(|id| format!("discord:@me:{id}"));
    assert_eq!(quiet, expected.into());
}

#[test]
#[cfg(feature = "discord")]
fn inactive_groups_are_left_silently_in_one_go() {
    use crate::application::CleanUpInput;
    use backcord_discord::service::Conversation;
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let snowflake = |ms: u64| (ms - 1_420_070_400_000) << 22;
    let now = crate::clock::now_ms();
    let conversation = |id: &str, quiet_days: u64, group: bool, request: bool| Conversation {
        id: id.into(),
        name: format!("Group {id}"),
        group,
        request,
        people: 3,
        last_message: snowflake(now - quiet_days * DAY),
        ..Default::default()
    };
    let mut app = discord_dms(vec![
        conversation("60", 400, true, false),
        conversation("61", 10, true, false),
        conversation("62", 400, true, true),
        conversation("63", 400, false, false),
        conversation("64", 200, true, false),
    ]);
    app.dispatch(Action::CleanUp(CleanUpInput::Open));
    let listed = |app: &Application| -> Vec<String> {
        let dialog = app.state.clean_up.as_ref().unwrap();
        dialog
            .groups
            .iter()
            .map(|group| group.room.clone())
            .filter(|room| room.ends_with(":60") || room.ends_with(":64") || room.ends_with(":61"))
            .collect()
    };
    assert_eq!(
        listed(&app),
        ["discord:@me:60", "discord:@me:64"],
        "quiet for six months, oldest first; no request or DM"
    );
    assert!(
        !app.state
            .clean_up
            .as_ref()
            .unwrap()
            .groups
            .iter()
            .any(|group| group.room.ends_with(":62") || group.room.ends_with(":63"))
    );
    app.dispatch(Action::CleanUp(CleanUpInput::Newest(true)));
    assert_eq!(listed(&app), ["discord:@me:64", "discord:@me:60"]);
    assert!(
        app.dispatch(Action::CleanUp(CleanUpInput::Leave))
            .is_empty(),
        "none ticked"
    );
    app.dispatch(Action::CleanUp(CleanUpInput::Pick("discord:@me:60".into())));
    app.dispatch(Action::CleanUp(CleanUpInput::Pick("discord:@me:61".into())));
    assert_eq!(
        app.state.clean_up.as_ref().unwrap().picked,
        ["discord:@me:60"],
        "only those listed"
    );
    assert!(matches!(
        app.dispatch(Action::CleanUp(CleanUpInput::Leave)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::LeaveGroups { rooms }))]
            if rooms == &["discord:@me:60"]
    ));
    app.dispatch(Action::CleanUp(CleanUpInput::Close));
    assert!(app.state.clean_up.is_some(), "stays while leaving");
    app.apply(Event::GroupsLeft(Err("429".into())));
    let dialog = app.state.clean_up.as_ref().unwrap();
    assert!(!dialog.leaving);
    assert_eq!(
        dialog.error.as_deref(),
        Some("Couldn't leave those Group DMs. Please try again.")
    );
    app.dispatch(Action::CleanUp(CleanUpInput::All(true)));
    assert!(app.state.clean_up.as_ref().unwrap().picked.len() >= 2);
    app.dispatch(Action::CleanUp(CleanUpInput::Leave));
    app.apply(Event::GroupsLeft(Ok(2)));
    assert!(app.state.clean_up.is_none());
    assert_eq!(app.state.notice.as_deref(), Some("Left 2 Group DMs"));
}

#[test]
#[cfg(feature = "discord")]
fn mutual_group_dms_are_the_groups_they_are_in() {
    use backcord_discord::service::Conversation;
    let group = |id: &str, name: &str, recipients: &[&str]| Conversation {
        id: id.into(),
        name: name.into(),
        group: true,
        people: recipients.len() + 1,
        recipients: recipients.iter().map(|&id| id.to_owned()).collect(),
        ..Default::default()
    };
    let app = discord_dms(vec![
        group("32", "With Annie", &["2", "3"]),
        group("33", "Others", &["3", "4"]),
    ]);
    let rooms = |user: &str| -> Vec<String> {
        app.mutual_groups(user)
            .into_iter()
            .map(|(room, _)| room)
            .collect()
    };
    assert!(rooms("2").contains(&"discord:@me:32".to_owned()));
    assert!(!rooms("2").contains(&"discord:@me:33".to_owned()));
    let both = rooms("3");
    assert!(
        both.contains(&"discord:@me:32".to_owned()) && both.contains(&"discord:@me:33".to_owned())
    );
    assert!(rooms("99").is_empty(), "no group with a stranger");
}

#[test]
#[cfg(feature = "discord")]
fn clean_up_lists_every_group_when_asked() {
    use crate::application::CleanUpInput;
    use backcord_discord::service::Conversation;
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let snowflake = |ms: u64| (ms - 1_420_070_400_000) << 22;
    let now = crate::clock::now_ms();
    let conversation = |id: &str, quiet_days: u64| Conversation {
        id: id.into(),
        name: format!("Group {id}"),
        group: true,
        people: 3,
        last_message: snowflake(now - quiet_days * DAY),
        ..Default::default()
    };
    let mut app = discord_dms(vec![conversation("70", 400), conversation("71", 2)]);
    app.dispatch(Action::CleanUp(CleanUpInput::Open));
    let listed = |app: &Application| -> Vec<String> {
        let dialog = app.state.clean_up.as_ref().unwrap();
        dialog
            .groups
            .iter()
            .map(|group| group.room.clone())
            .filter(|room| room.ends_with(":70") || room.ends_with(":71"))
            .collect()
    };
    assert_eq!(listed(&app), ["discord:@me:70"], "only the quiet one");
    app.dispatch(Action::CleanUp(CleanUpInput::All(true)));
    app.dispatch(Action::CleanUp(CleanUpInput::Everyone(true)));
    assert_eq!(listed(&app), ["discord:@me:70", "discord:@me:71"]);
    let dialog = app.state.clean_up.as_ref().unwrap();
    assert!(dialog.everyone);
    assert!(
        dialog.picked.iter().any(|room| room == "discord:@me:70")
            && !dialog.picked.iter().any(|room| room == "discord:@me:71"),
        "the ticks stay"
    );
    app.dispatch(Action::CleanUp(CleanUpInput::Everyone(false)));
    assert_eq!(listed(&app), ["discord:@me:70"]);
}

/// Summon Henchmen's "react with all": every saved account but this one
/// and those unticked reacts with the open message's reactions; asked
/// before the accounts were listed, it waits for them; the answer says
/// how many reacted.
#[test]
#[cfg(feature = "discord")]
fn henchmen_react_with_all_once_the_accounts_are_listed() {
    use crate::application::HenchInput;
    use crate::chat::SavedAccount;
    use crate::henchmen::{HenchAnswer, HenchAsk};
    let mut app = discord_dms(vec![]);
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::SelectRoom("discord:@me:30".into()));
    let react = |app: &mut Application, add: bool| {
        app.dispatch(Action::Henchmen(HenchInput::ReactAll {
            item: "d:5".into(),
            add,
            skip: vec!["3".into()],
        }))
    };
    let asked = |effects: &[Effect]| {
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Henchmen(HenchAsk::React {
                accounts,
                room,
                item,
                add,
            }))) => {
                assert_eq!((room.as_str(), item.as_str()), ("discord:@me:30", "d:5"));
                Some((accounts.clone(), *add))
            }
            _ => None,
        })
    };
    // No accounts listed yet: they're listed first.
    assert_eq!(asked(&react(&mut app, true)), None);
    let saved = |id: &str| SavedAccount {
        id: id.into(),
        name: format!("alt {id}"),
        avatar: None,
    };
    let effects = app.apply(Event::SavedAccounts(vec![
        saved("1"),
        saved("2"),
        saved("3"),
        saved("4"),
    ]));
    assert_eq!(
        asked(&effects),
        Some((vec!["2".to_owned(), "4".to_owned()], true)),
        "not this account, nor the one unticked"
    );
    let tally = |reacted, blind, refused| crate::henchmen::ReactTally {
        reacted,
        blind,
        refused,
        ..Default::default()
    };
    // Started: how many come, with how many emoji.
    app.apply(Event::Henchmen(HenchAnswer::Started {
        add: true,
        accounts: 2,
        emojis: 3,
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Henchmen are reacting… (2 accounts, 3 emoji)")
    );
    app.apply(Event::Henchmen(HenchAnswer::Reacted {
        add: true,
        accounts: 2,
        emojis: 3,
        tally: tally(1, 0, 1),
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("1 of 2 henchmen reacted.")
    );
    // Some reactions refused: the notice says so.
    app.apply(Event::Henchmen(HenchAnswer::Reacted {
        add: true,
        accounts: 2,
        emojis: 3,
        tally: crate::henchmen::ReactTally {
            reacted: 2,
            partly: 1,
            ..Default::default()
        },
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("2 of 2 henchmen reacted; Discord refused some reactions.")
    );
    // None reacted: the notice says why.
    app.apply(Event::Henchmen(HenchAnswer::Reacted {
        add: true,
        accounts: 2,
        emojis: 2,
        tally: tally(0, 0, 2),
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("No henchman reacted: Discord refused their reactions.")
    );
    app.apply(Event::Henchmen(HenchAnswer::Reacted {
        add: true,
        accounts: 2,
        emojis: 2,
        tally: tally(0, 2, 0),
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("No henchman reacted: none of them can see this channel.")
    );
    // Listed now, it goes at once; and takes them back.
    assert_eq!(
        asked(&react(&mut app, false)),
        Some((vec!["2".to_owned(), "4".to_owned()], false))
    );
    app.apply(Event::Henchmen(HenchAnswer::Reacted {
        add: false,
        accounts: 2,
        emojis: 0,
        tally: tally(0, 0, 0),
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("This message has no reactions for your henchmen to copy.")
    );
    // Alone, there's no one to come.
    app.state.saved_accounts = vec![saved("1")];
    assert_eq!(asked(&react(&mut app, true)), None);
    assert!(
        app.state
            .notice
            .as_deref()
            .unwrap()
            .starts_with("No henchmen yet")
    );
}

/// Solo media and Solo testo: a chat asked for runs at once, then each
/// time it's due; the newest message a whole run read is kept for the
/// next; choosing the other mode stops the run going on and reads the
/// history again; Stop forgets the chat.
#[test]
#[cfg(feature = "discord")]
fn solo_media_and_solo_testo_run_a_chat_on_schedule() {
    use crate::application::AutoPurgeInput;
    use crate::auto_purge::PurgeMode;
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    assert!(app.state.may_auto_purge(&dm));
    let start = |app: &mut Application, mode: PurgeMode| {
        app.dispatch(Action::AutoPurge(AutoPurgeInput::Start {
            room: dm.clone(),
            mode,
            every_min: 5,
        }))
    };
    let runs = |effects: &[Effect]| -> Vec<(String, PurgeMode, Option<String>, bool)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::AutoPurge {
                    room,
                    mode,
                    after,
                    others,
                })) => Some((room.clone(), *mode, after.clone(), *others)),
                _ => None,
            })
            .collect()
    };
    // Off until its plug-in is on.
    assert!(start(&mut app, PurgeMode::MediaOnly).is_empty());
    app.dispatch(Action::AutoPurge(AutoPurgeInput::Plugins {
        media_only: true,
        text_only: true,
        media_others: true,
        text_others: false,
    }));
    let version = app.state.auto_purge.version;
    assert_eq!(app.state.next_auto_purge(), None, "no chat asked for");
    assert_eq!(
        runs(&start(&mut app, PurgeMode::MediaOnly)),
        [(dm.clone(), PurgeMode::MediaOnly, None, false)],
        "at once, the whole history, and never others' in a DM"
    );
    assert_eq!(app.state.next_auto_purge(), None, "the run goes on");
    assert!(
        app.state.auto_purge.version > version,
        "the window keeps it"
    );
    assert!(runs(&app.dispatch(Action::AutoPurge(AutoPurgeInput::Tick))).is_empty());
    let ended = |app: &mut Application, mode: PurgeMode, whole: bool| {
        app.apply(Event::AutoPurged {
            room: dm.clone(),
            mode,
            deleted: 2,
            ended: true,
            newest: Some("90".into()),
            whole,
            error: None,
        })
    };
    ended(&mut app, PurgeMode::MediaOnly, true);
    let chat = app.state.auto_purge.of(&dm).unwrap();
    assert_eq!(chat.newest.as_deref(), Some("90"));
    assert!(!chat.running);
    assert!(
        app.state
            .notice
            .as_deref()
            .unwrap()
            .contains("2 messages deleted")
    );
    // Not due for five minutes; then only what came after the newest.
    let now = crate::clock::now_ms();
    let next = app.state.next_auto_purge().expect("the next run");
    assert!(next > now + 4 * 60_000 && next <= now + 5 * 60_000);
    app.state.discord_online = false;
    assert_eq!(app.state.next_auto_purge(), None, "nothing runs offline");
    app.state.discord_online = true;
    assert!(runs(&app.auto_purge_due(now)).is_empty());
    // With the clock put back two hours it's due at once, and the window
    // looks for it.
    let back = app.state.auto_purge_put_back();
    assert!(now >= back && now - 7_200_000 < back);
    let mut set_right = app.state.auto_purge.of(&dm).unwrap().clone();
    assert!(set_right.due(now - 7_200_000));
    set_right.running = true;
    assert!(!set_right.due(now - 7_200_000));
    assert_eq!(
        runs(&app.auto_purge_due(now + 5 * 60_000 + 1_000)),
        [(dm.clone(), PurgeMode::MediaOnly, Some("90".into()), false)]
    );
    // The other mode stops the run going on, and reads from the start
    // once that run ended; a stopped run's newest isn't kept.
    let effects = start(&mut app, PurgeMode::TextOnly);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::StopAutoPurge { room })) if *room == dm
    )));
    assert!(runs(&effects).is_empty(), "the stopped run ends first");
    ended(&mut app, PurgeMode::MediaOnly, false);
    let chat = app.state.auto_purge.of(&dm).unwrap();
    assert_eq!(
        (chat.mode, chat.newest.as_deref()),
        (PurgeMode::TextOnly, None)
    );
    assert_eq!(
        runs(&app.dispatch(Action::AutoPurge(AutoPurgeInput::Tick))),
        [(dm.clone(), PurgeMode::TextOnly, None, false)]
    );
    // Its plug-in turned off stops the run; the chat stays asked for.
    let effects = app.dispatch(Action::AutoPurge(AutoPurgeInput::Plugins {
        media_only: true,
        text_only: false,
        media_others: false,
        text_others: false,
    }));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopAutoPurge { .. }
        ))]
    ));
    assert!(app.state.auto_purge.active(&dm).is_none());
    assert!(app.state.auto_purge.of(&dm).is_some());
    // Stop forgets it.
    app.dispatch(Action::AutoPurge(AutoPurgeInput::Stop(dm.clone())));
    assert!(app.state.auto_purge.of(&dm).is_none());
}

/// The chats kept in `layout.json` come back as the window opens, and run
/// once Discord connects, from the newest message kept.
#[test]
#[cfg(feature = "discord")]
fn solo_media_chats_kept_from_before_run_again() {
    use crate::application::AutoPurgeInput;
    use crate::auto_purge::{AutoPurgeChat, PurgeMode};
    let mut app = discord_dms(vec![]);
    let kept: AutoPurgeChat = serde_json::from_str(
        r#"{"room":"discord:@me:30","user":"1","name":"Annie","mode":"media_only","every_min":60,"newest":"77"}"#,
    )
    .unwrap();
    app.dispatch(Action::AutoPurge(AutoPurgeInput::Restore(vec![kept])));
    app.dispatch(Action::AutoPurge(AutoPurgeInput::Plugins {
        media_only: true,
        text_only: false,
        media_others: false,
        text_others: false,
    }));
    let effects = app.dispatch(Action::AutoPurge(AutoPurgeInput::Tick));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AutoPurge { mode: PurgeMode::MediaOnly, after: Some(after), .. }))] if after == "77"
    ));
}

/// "Others' messages too" turned off stops the runs that delete them;
/// turned on, or changed for the other plug-in, it stops nothing.
#[test]
#[cfg(feature = "discord")]
fn solo_media_no_longer_for_others_stops_its_run() {
    use crate::application::AutoPurgeInput;
    use crate::auto_purge::AutoPurgeChat;
    let mut app = discord_dms(vec![]);
    let mut kept: AutoPurgeChat = serde_json::from_str(
        r#"{"room":"discord:@me:30","user":"1","name":"Annie","mode":"media_only","every_min":60}"#,
    )
    .unwrap();
    kept.running = true;
    app.state.auto_purge.chats = vec![kept];
    let mut others = |media_others: bool, text_others: bool| {
        app.dispatch(Action::AutoPurge(AutoPurgeInput::Plugins {
            media_only: true,
            text_only: true,
            media_others,
            text_others,
        }))
    };
    assert!(others(false, true).is_empty());
    assert!(others(true, true).is_empty());
    assert!(others(true, false).is_empty(), "the other plug-in's");
    assert!(matches!(
        others(false, false).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::StopAutoPurge { room }))]
            if room == "discord:@me:30"
    ));
}

/// A chat another account asked for, or one kept from before accounts were
/// told apart, never runs with this account's login; started again it's
/// this account's, read from its first message.
#[test]
#[cfg(feature = "discord")]
fn solo_media_chats_of_another_account_wait() {
    use crate::application::AutoPurgeInput;
    use crate::auto_purge::{AutoPurgeChat, PurgeMode};
    for user in [None, Some("9".to_owned())] {
        let mut app = discord_dms(vec![]);
        let mut kept: AutoPurgeChat = serde_json::from_str(
            r#"{"room":"discord:@me:30","name":"Annie","mode":"media_only","every_min":60,"newest":"77"}"#,
        )
        .unwrap();
        kept.user = user;
        app.dispatch(Action::AutoPurge(AutoPurgeInput::Restore(vec![kept])));
        app.dispatch(Action::AutoPurge(AutoPurgeInput::Plugins {
            media_only: true,
            text_only: false,
            media_others: false,
            text_others: false,
        }));
        assert!(
            app.dispatch(Action::AutoPurge(AutoPurgeInput::Tick))
                .is_empty()
        );
        let effects = app.dispatch(Action::AutoPurge(AutoPurgeInput::Start {
            room: "discord:@me:30".into(),
            mode: PurgeMode::MediaOnly,
            every_min: 60,
        }));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::AutoPurge { after: None, .. }
            ))]
        ));
        let chat = app.state.auto_purge.of("discord:@me:30").unwrap();
        assert_eq!(chat.user.as_deref(), Some("1"));
    }
}

/// Discord refused the saved login (4004): rather than "can't connect"
/// until signed out and in by hand, the dead login is forgotten and the
/// sign-in shows why, the account kept there to sign in to again; once.
#[test]
#[cfg(feature = "discord")]
fn a_refused_login_takes_you_to_sign_in_again() {
    use backcord_discord::service::{REFUSED_LOGIN, Status};
    let mut app = discord_dms(vec![]);
    let mut snapshot = (*app.discord.clone().expect("linked")).clone();
    snapshot.status = Status::Offline(REFUSED_LOGIN.into());
    let user = snapshot.user_id.clone().expect("signed in");
    let snapshot = Arc::new(snapshot);
    // With no name to show, it goes.
    let mut nameless = discord_dms(vec![]);
    nameless.state.account_name = None;
    let mut unnamed = (*snapshot).clone();
    unnamed.account = None;
    assert!(matches!(
        nameless.apply(Event::Discord(Arc::new(unnamed))).as_slice(),
        [
            Effect::Backend(Command::Discord(DiscordCommand::ForgetAccount(id))),
            Effect::Backend(Command::Discord(DiscordCommand::Unlink)),
        ] if *id == user
    ));
    // Known by name, it stays for the sign-in to offer again.
    app.state.account_name = Some("Me".into());
    let effects = app.apply(Event::Discord(snapshot.clone()));
    assert!(matches!(
        effects.as_slice(),
        // Kept first: unlinking forgets what it signs in with.
        [
            Effect::Backend(Command::Discord(DiscordCommand::SignedOut(account))),
            Effect::Backend(Command::Discord(DiscordCommand::Unlink)),
        ] if account.id == user && account.name == "Me"
    ));
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Failed(note)) if note == REFUSED_LOGIN
    ));
    assert!(
        app.apply(Event::Discord(snapshot)).is_empty(),
        "signed out once"
    );
    app.state.account = Some("Me".into());
    let dm = "discord:@me:30".to_owned();
    app.state.drafts.insert(dm.clone(), "half written".into());
    app.state.favorite_gifs = Some(vec![]);
    app.apply(Event::DiscordUnlinked);
    assert!(
        cfg!(feature = "matrix") || app.state.account.is_none(),
        "the sign-in shows"
    );
    assert!(
        !app.state.drafts.contains_key(&dm) && app.state.favorite_gifs.is_none(),
        "nothing of it is left for the next account"
    );
    assert!(!app.state.discord_linked);
    assert!(
        app.state.may_link_discord(),
        "the sign-in takes a new login"
    );
    assert!(
        matches!(&app.state.discord_link, Some(DiscordLink::Failed(_))),
        "saying why"
    );
}

#[test]
#[cfg(feature = "discord")]
fn unlinking_stops_cancella_tutto_with_the_login_it_forgets() {
    let mut app = discord_dms(vec![]);
    let dm = "discord:@me:30".to_owned();
    app.dispatch(Action::AskDeleteAll(dm.clone()));
    app.dispatch(Action::DeleteAll);
    assert!(app.state.deleting_all(&dm).is_some());
    let effects = app.apply(Event::DiscordUnlinked);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::StopDeleteAll { place })) if *place == dm
    )));
    assert!(app.state.deleting_all(&dm).is_none());
}

/// A call asked for before another DM started rings only its person, though
/// the other's DM opens first.
#[test]
#[cfg(feature = "discord")]
fn a_call_waiting_for_its_dm_isnt_made_in_another() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let snapshot = |dms: &[(&str, &str)]| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: dms
            .iter()
            .map(|(id, person)| Conversation {
                id: (*id).into(),
                name: "DM".into(),
                person: Some((*person).into()),
                people: 2,
                ..Default::default()
            })
            .map(Arc::new)
            .collect(),
        ..Default::default()
    };
    let joined = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Voice(voice::Command::Join(room))) => Some(room.clone()),
                _ => None,
            })
            .collect()
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(&[])));
    app.starting_dm = true;
    app.pending_call = Some("7".into());
    app.dispatch(Action::MessagePerson("8".into()));
    app.apply(Event::DmStarted(Ok("discord:@me:32".into())));
    let effects = app.apply(discord_event(snapshot(&[("32", "8")])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:32"));
    assert!(joined(&effects).is_empty(), "nobody else is rung");
    app.apply(Event::DmStarted(Ok("discord:@me:33".into())));
    let effects = app.apply(discord_event(snapshot(&[("32", "8"), ("33", "7")])));
    assert_eq!(joined(&effects), ["discord:@me:33"]);
    assert!(app.pending_call.is_none());
}

#[test]
fn a_dm_started_with_its_dialog_open_leaves_nothing_waiting() {
    let mut app = connected();
    app.state.new_dm = Some(NewDm::default());
    app.starting_dm = true;
    app.apply(Event::DmStarted(Ok("dm".into())));
    assert!(app.state.new_dm.is_none());
    assert!(!app.starting_dm, "the next DM opened isn't taken for it");
}

/// A file of friends to add sent its requests as it was picked.
#[test]
#[cfg(feature = "discord")]
fn friends_from_a_file_wait_for_a_second_press() {
    use crate::application::{MassInput, MassKind, MassStep};
    let mut app = discord_dms(vec![]);
    app.dispatch(Action::MassActions(MassInput::Open));
    let users = vec!["2".to_owned(), "80".to_owned(), "81".to_owned()];
    assert!(
        app.dispatch(Action::MassActions(MassInput::AddFriends(users)))
            .is_empty()
    );
    let press = || Action::MassActions(MassInput::Run(MassKind::AddFriends));
    assert!(app.dispatch(press()).is_empty(), "asks first");
    let wanted = ["80", "81"].map(|user| MassStep::AddFriend(user.to_owned()));
    assert!(matches!(
        app.dispatch(press()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Mass { steps }))] if *steps == wanted
    ));
    assert!(matches!(
        app.dispatch(Action::MassActions(MassInput::Stop))
            .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::StopMass))]
    ));
    assert_eq!(app.state.mass_actions.as_ref().unwrap().running, None);
}
