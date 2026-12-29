//! Moving between conversations, servers and screens, and back and forward.

use super::*;

#[test]
fn the_requests_screen_stands_in_for_a_conversation() {
    let mut app = connected();
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    assert!(matches!(
        app.dispatch(Action::OpenDmScreen(DmScreen::Requests))
            .as_slice(),
        [Effect::Backend(Command::CloseRoom)]
    ));
    assert_eq!(app.state.dm_screen, Some(DmScreen::Requests));
    assert_eq!(app.state.selected, None);
    // The lists changing doesn't pick a conversation over it.
    let rooms = owned(&app.state.rooms);
    let servers = owned(&app.state.servers);
    app.apply(Event::Rooms(RoomIndex { rooms, servers }));
    assert_eq!(app.state.dm_screen, Some(DmScreen::Requests));
    assert_eq!(app.state.selected, None);
    // The friends list takes its place, with no conversation to close.
    assert!(
        app.dispatch(Action::OpenDmScreen(DmScreen::Friends))
            .is_empty()
    );
    assert_eq!(app.state.dm_screen, Some(DmScreen::Friends));
    // Choosing a conversation, or a server, closes it.
    app.dispatch(Action::SelectRoom("dm".into()));
    assert_eq!(app.state.dm_screen, None);
    app.dispatch(Action::OpenDmScreen(DmScreen::Requests));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(app.state.dm_screen, None);
    assert!(
        app.dispatch(Action::OpenDmScreen(DmScreen::Requests))
            .is_empty(),
        "only among DMs"
    );
}

/// Where a room was last found is only where it's looked for first.
#[test]
fn rooms_are_found_where_they_are_now() {
    let mut app = connected();
    let state = &mut app.state;
    let id = |room: Option<&Arc<ChatRoom>>| room.map(|room| room.id.clone());
    assert_eq!(id(state.room("games")).as_deref(), Some("games"));
    state.rooms.reverse();
    assert_eq!(id(state.room("games")).as_deref(), Some("games"));
    state.rooms.retain(|room| room.id != "games");
    assert_eq!(id(state.room("games")), None);

    assert_eq!(id(state.dm_room("bob")), None);
    for room in &mut state.rooms {
        if room.id == "dm" {
            Arc::make_mut(room).person = Some("bob".into());
        }
    }
    state.list_changes += 1;
    assert_eq!(
        id(state.dm_room("bob")).as_deref(),
        Some("dm"),
        "a DM since"
    );
    state.rooms.reverse();
    assert_eq!(id(state.dm_room("bob")).as_deref(), Some("dm"));
}

#[test]
fn locked_channels_show_without_asking_for_their_messages() {
    let mut app = Application::default();
    app.apply(Event::Connected {
        user: "@alice:test".into(),
        trusted: true,
        storage: "test",
    });
    app.apply(Event::Rooms(RoomIndex {
        rooms: vec![
            preview_room("general", "general", false, 3),
            ChatRoom {
                locked: true,
                ..preview_room("secret", "secret", false, 3)
            },
        ],
        servers: vec![ChatServer {
            id: "friends".into(),
            name: "Friends".into(),
            channels: vec!["general".into(), "secret".into()],
            discord: false,
            muted: false,
            unavailable: false,
            icon: None,
            folder: None,
            hide_muted: false,
            community: false,
            pinned: Vec::new(),
            ..Default::default()
        }],
    }));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(matches!(
        app.dispatch(Action::SelectRoom("secret".into())).as_slice(),
        [Effect::Backend(Command::CloseRoom)]
    ));
    assert!(app.state.room_ready);
    assert!(app.state.notice.is_some());
}

#[test]
fn notifications_name_the_place_and_open_it() {
    let mut app = connected();
    let notify = |app: &mut Application, room: &str| {
        let effects = app.apply(Event::Notify(chat::Notification {
            room: room.into(),
            author: "Sam".into(),
            body: "Thinking co-op".into(),
            avatar: None,
            mention: false,
            english_body: false,
            told: Default::default(),
        }));
        match effects.as_slice() {
            [Effect::Notify(alert)] => (alert.room.clone(), alert.title.clone()),
            _ => panic!("expected one notification"),
        }
    };
    assert_eq!(
        notify(&mut app, "games"),
        ("games".into(), "Sam in games".into())
    );
    assert_eq!(
        notify(&mut app, "unknown"),
        ("unknown".into(), "Sam".into())
    );
    // Opening a channel from DMs goes to its server first.
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    app.dispatch(Action::Open("games".into()));
    assert_eq!(app.state.navigation, Navigation::Server("friends".into()));
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    app.dispatch(Action::Open("dm".into()));
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
}

#[test]
fn navigation_restores_each_scope_selection_and_draft() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("DM draft".into()));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("games".into()));
    app.dispatch(Action::SetDraft("Games draft".into()));
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    assert_eq!(app.state.draft(), "DM draft");
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    assert_eq!(app.state.draft(), "Games draft");
    assert!(app.dispatch(Action::SelectRoom("dm".into())).is_empty());
    assert_eq!(app.state.selected.as_deref(), Some("games"));
}

#[test]
fn servers_open_their_last_channel_across_runs_or_the_top_one() {
    let mut app = connected();
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(
        app.state.selected.as_deref(),
        Some("general"),
        "top channel"
    );
    app.dispatch(Action::SelectRoom("games".into()));
    let kept = app.last_channels();
    assert_eq!(kept.get("friends").map(String::as_str), Some("games"));

    let mut next = connected();
    next.remember_channels(kept);
    next.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(next.state.selected.as_deref(), Some("games"));

    let mut stale = connected();
    stale.remember_channels(HashMap::from([("friends".into(), "gone".into())]));
    stale.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(stale.state.selected.as_deref(), Some("general"));
}

#[test]
fn the_quick_switcher_finds_places_as_discords_does() {
    // Matrix rooms, with a Space as the server.
    let mut app = connected();
    app.state.rooms.extend(
        [
            ChatRoom {
                locked: true,
                ..preview_room("staff", "staff", false, 3)
            },
            ChatRoom {
                category: crate::discord::REQUESTS.into(),
                request: true,
                ..preview_room("request", "Ronja", true, 2)
            },
        ]
        .map(Arc::new),
    );
    app.dispatch(Action::Open("dm".into()));
    app.dispatch(Action::Open("games".into()));
    app.dispatch(Action::Open("general".into()));
    let listed = |app: &Application| -> Vec<String> {
        app.state
            .switcher_places()
            .iter()
            .map(|place| place.name().to_owned())
            .collect()
    };
    assert!(listed(&app).is_empty(), "closed");
    app.dispatch(Action::ToggleSwitcher);
    // Those opened lately, but not the one open.
    assert_eq!(listed(&app), ["games", "DM"]);
    // A search finds servers too, those as good by name, but not what this
    // account can't read, nor message requests; of those as good, the
    // conversations opened lately first, the latest first.
    app.dispatch(Action::SearchSwitcher("s".into()));
    assert_eq!(listed(&app), ["games", "Friends"]);
    app.dispatch(Action::SearchSwitcher("g".into()));
    assert_eq!(listed(&app), ["general", "games", "Lounge"]);
    app.dispatch(Action::SearchSwitcher("ronja".into()));
    assert!(listed(&app).is_empty());
    app.dispatch(Action::SearchSwitcher("#g".into()));
    assert_eq!(listed(&app), ["general", "games"]);
    app.dispatch(Action::SearchSwitcher("!".into()));
    assert_eq!(listed(&app), ["Lounge", "Party"]);
    app.dispatch(Action::SearchSwitcher("*f".into()));
    assert_eq!(listed(&app), ["Friends"]);
    // Going to a place closes it; a server shows its channel shown last.
    app.dispatch(Action::SwitchTo("dm".into()));
    assert!(app.state.switcher.is_none());
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    app.dispatch(Action::ToggleSwitcher);
    app.dispatch(Action::SwitchTo("friends".into()));
    assert_eq!(app.state.navigation, Navigation::Server("friends".into()));
    assert_eq!(app.state.selected.as_deref(), Some("general"));
    app.dispatch(Action::ToggleSwitcher);
    app.dispatch(Action::ToggleSwitcher);
    assert!(app.state.switcher.is_none());
    // A dialog keeps the keyboard.
    app.dispatch(Action::OpenNewDm);
    assert!(app.state.new_dm.is_some());
    app.dispatch(Action::ToggleSwitcher);
    assert!(app.state.switcher.is_none());
}

#[test]
fn the_quick_switcher_finds_people_in_servers_in_common() {
    use crate::chat::{Command, DiscordCommand, SwitcherPerson};
    let mut app = connected();
    app.state.discord_linked = true;
    app.dispatch(Action::ToggleSwitcher);
    let asks = |effects: &[Effect]| -> Option<String> {
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::SwitcherPeople { query })) => {
                Some(query.clone())
            }
            _ => None,
        })
    };
    assert_eq!(
        asks(&app.dispatch(Action::SearchSwitcher("a".into()))).as_deref(),
        Some("a"),
        "from the first letter"
    );
    assert_eq!(
        asks(&app.dispatch(Action::SearchSwitcher("#an".into()))),
        None,
        "channels"
    );
    assert_eq!(
        asks(&app.dispatch(Action::SearchSwitcher(">mute".into()))),
        None,
        "the window's command palette"
    );
    assert_eq!(
        asks(&app.dispatch(Action::SearchSwitcher("@An".into()))).as_deref(),
        Some("an")
    );
    let annika = SwitcherPerson {
        id: "77".into(),
        name: "Annika".into(),
        username: Some("annika".into()),
        avatar: None,
        friend: false,
        server: Some("Club".into()),
        tag: None,
    };
    app.apply(Event::SwitcherPeople {
        query: "an".into(),
        people: vec![annika.clone()],
    });
    let names = |app: &Application| -> Vec<String> {
        app.state
            .switcher_places()
            .iter()
            .map(|place| place.name().to_owned())
            .collect()
    };
    assert_eq!(names(&app), ["Annika"]);
    // An answer for an older search doesn't replace the people.
    app.dispatch(Action::SearchSwitcher("@bo".into()));
    app.apply(Event::SwitcherPeople {
        query: "an".into(),
        people: vec![],
    });
    assert_eq!(app.state.switcher_people, [annika]);
    assert!(names(&app).is_empty());
    // Going to them opens their DM.
    let effects = app.dispatch(Action::SwitchTo(format!("{SWITCHER_PERSON}77")));
    assert!(app.state.switcher.is_none());
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::StartDm { id, discord: true }) if id == "77"
    )));
}

#[test]
fn find_a_conversation_opens_the_quick_switcher() {
    let mut app = connected();
    app.dispatch(Action::FindConversation);
    assert_eq!(app.state.switcher.as_deref(), Some(""));
    app.dispatch(Action::SearchSwitcher("g".into()));
    // Pressed again, it stays open, as it is.
    app.dispatch(Action::FindConversation);
    assert_eq!(app.state.switcher.as_deref(), Some("g"));
}

#[test]
fn room_membership_loss_moves_selection_and_server_loss_returns_to_dms() {
    let mut app = connected();
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("games".into()));
    app.dispatch(Action::SetDraft("Keep me".into()));
    let rooms = app
        .state
        .rooms
        .iter()
        .filter(|room| room.id != "games")
        .map(|room| (**room).clone())
        .collect();
    let servers = owned(&app.state.servers);
    app.apply(Event::Rooms(RoomIndex { rooms, servers }));
    assert_eq!(app.state.selected.as_deref(), Some("general"));
    let rooms = owned(&app.state.rooms);
    app.apply(Event::Rooms(RoomIndex {
        rooms,
        servers: vec![],
    }));
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
}

#[test]
fn rooms_and_servers_link_and_name_themselves_as_their_networks_do() {
    assert_eq!(
        network_link("discord:10:21"),
        "https://discord.com/channels/10/21"
    );
    assert_eq!(
        network_link("discord:@me:30"),
        "https://discord.com/channels/@me/30"
    );
    assert_eq!(
        network_link("discord:10"),
        "https://discord.com/channels/10"
    );
    assert_eq!(
        network_link("!abc:example.org"),
        "https://matrix.to/#/!abc:example.org?via=example.org"
    );
    assert_eq!(network_link("!abc"), "https://matrix.to/#/!abc");
    assert_eq!(network_id("discord:10:21"), "21");
    assert_eq!(network_id("discord:10"), "10");
    assert_eq!(network_id("!abc:example.org"), "!abc:example.org");
}

#[test]
#[cfg(feature = "discord")]
fn discord_channels_join_unless_locked_and_hidden_ones_show_on_request() {
    use backcord_discord::{
        ready::{Access, Channel, Server},
        service::{Snapshot, Status},
    };
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                voice_channels: vec![
                    Channel {
                        id: "11".into(),
                        name: "Lounge".into(),
                        ..Default::default()
                    },
                    Channel {
                        id: "12".into(),
                        name: "Staff".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            &[(
                "12",
                ChannelMarks {
                    access: Access::Hidden,
                    ..Default::default()
                },
            )],
        )],
        ..Default::default()
    }));
    assert!(app.state.servers.iter().any(|server| server.discord));
    assert!(app.state.can_join_voice("discord:10:11"));
    assert!(
        !app.state
            .rooms
            .iter()
            .any(|room| room.id == "discord:10:12")
    );

    app.dispatch(Action::ShowHiddenChannels(true));
    assert!(
        app.state
            .rooms
            .iter()
            .any(|room| room.id == "discord:10:12" && room.locked)
    );
    assert!(!app.state.can_join_voice("discord:10:12"));
    assert!(
        app.dispatch(Action::RequestJoinVoice("discord:10:12".into()))
            .is_empty()
    );
    let effects = app.dispatch(Action::RequestJoinVoice("discord:10:11".into()));
    // Its server's calls come live from then on, as Discord's client
    // subscribes to the server of a voice channel selected.
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::Backend(Command::Voice(voice::Command::Join(id))),
            Effect::Backend(Command::Discord(DiscordCommand::PeekServer { server })),
        ] if id == "discord:10:11" && server == "discord:10"
    ));
}

/// With Show Hidden Channels on, a server opens on the first channel this
/// account can read, not on a hidden one above it.
#[test]
#[cfg(feature = "discord")]
fn a_server_opens_past_the_channels_hidden_from_this_account() {
    use backcord_discord::{
        ready::{Access, Channel, Server},
        service::{Snapshot, Status},
    };
    let channel = |id: &str, name: &str, position| Channel {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                text_channels: vec![channel("11", "staff", 0), channel("12", "general", 1)],
                ..Default::default()
            },
            &[(
                "11",
                ChannelMarks {
                    access: Access::Hidden,
                    ..Default::default()
                },
            )],
        )],
        ..Default::default()
    }));
    app.dispatch(Action::ShowHiddenChannels(true));
    assert!(app.state.rooms.iter().any(|room| room.locked));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:12"));
}

/// As in Discord, a server whose first category holds voice channels opens
/// on the text channel under them; one with voice channels alone, on the
/// first of those.
#[test]
#[cfg(feature = "discord")]
fn a_server_opens_on_a_text_channel_before_a_voice_one() {
    use backcord_discord::{
        ready::{self, permission},
        service::{Snapshot, Status},
    };
    let opened = |text: bool| {
        let mut channels = vec![
            serde_json::json!({"id": "4", "type": 4, "name": "Voice", "position": 0}),
            serde_json::json!({"id": "5", "type": 4, "name": "Talk", "position": 1}),
            serde_json::json!({"id": "14", "type": 2, "name": "Lounge", "position": 0,
                               "parent_id": "4"}),
        ];
        if text {
            channels.push(serde_json::json!({"id": "11", "type": 0, "name": "general",
                                             "position": 0, "parent_id": "5"}));
        }
        let server = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0,
                       "permissions": permission::VIEW_CHANNEL.to_string()}],
            "channels": channels,
        }))
        .unwrap();
        let mut app = connected();
        app.apply(discord_event(Snapshot {
            status: Status::Online,
            servers: vec![marked(server, &[])],
            ..Default::default()
        }));
        app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
        app.state.selected.clone()
    };
    assert_eq!(opened(true).as_deref(), Some("discord:10:11"));
    assert_eq!(opened(false).as_deref(), Some("discord:10:14"));
}

#[test]
fn back_and_forward_walk_the_conversations_visited_without_recording_the_walk() {
    let mut app = connected();
    app.state.selected = None;
    app.dispatch(Action::Open("general".into()));
    app.state.nav_back.clear();
    assert!(!app.state.can_go_back() && !app.state.can_go_forward());
    app.dispatch(Action::Open("games".into()));
    app.dispatch(Action::Open("dm".into()));
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    assert!(app.state.can_go_back() && !app.state.can_go_forward());

    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.selected.as_deref(), Some("general"));
    assert!(!app.state.can_go_back() && app.state.can_go_forward());
    // Nowhere further back.
    assert!(app.dispatch(Action::NavigateBack).is_empty());
    assert_eq!(app.state.selected.as_deref(), Some("general"));

    app.dispatch(Action::NavigateForward);
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    // Opening something new drops what was forward, as a browser does.
    app.dispatch(Action::Open("lounge".into()));
    assert!(!app.state.can_go_forward());
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.selected.as_deref(), Some("general"));
}

#[test]
fn back_and_forward_return_to_the_screens_of_the_dm_list() {
    let mut app = connected();
    app.state.nav_back.clear();
    let screen = |app: &Application| app.state.dm_screen;
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    // Opening the screen already open records nothing.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::OpenDmScreen(DmScreen::Requests));
    assert_eq!(
        app.state.nav_back,
        [
            HistoryPlace::Room("dm".into()),
            HistoryPlace::Dm(DmScreen::Friends)
        ]
    );
    assert!(app.state.can_go_back() && !app.state.can_go_forward());

    app.dispatch(Action::NavigateBack);
    assert_eq!(screen(&app), Some(DmScreen::Friends));
    assert_eq!(app.state.selected, None);
    assert!(app.state.can_go_back() && app.state.can_go_forward());
    app.dispatch(Action::NavigateBack);
    assert_eq!(screen(&app), None);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    assert!(!app.state.can_go_back() && app.state.can_go_forward());

    // Forward goes through the screens again, and the walk records nothing.
    app.dispatch(Action::NavigateForward);
    assert_eq!(screen(&app), Some(DmScreen::Friends));
    app.dispatch(Action::NavigateForward);
    assert_eq!(screen(&app), Some(DmScreen::Requests));
    assert!(!app.state.can_go_forward());
    assert!(app.state.nav_forward.is_empty());
    assert_eq!(app.state.nav_back.len(), 2);

    // A new visit drops what was forward.
    app.dispatch(Action::NavigateBack);
    app.dispatch(Action::SelectRoom("dm".into()));
    assert!(!app.state.can_go_forward());
    app.dispatch(Action::NavigateBack);
    assert_eq!(screen(&app), Some(DmScreen::Friends));
}

#[test]
fn back_from_a_server_returns_to_the_friends_list_among_the_direct_messages() {
    let mut app = connected();
    app.state.nav_back.clear();
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(app.state.dm_screen, None);
    assert!(app.state.selected.is_some());
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert_eq!(app.state.dm_screen, Some(DmScreen::Friends));
    assert_eq!(app.state.selected, None);
    app.dispatch(Action::NavigateForward);
    assert_eq!(app.state.navigation, Navigation::Server("friends".into()));
    assert_eq!(app.state.dm_screen, None);
}

#[test]
fn a_place_that_is_gone_is_skipped_and_the_history_keeps_fifty() {
    let mut app = connected();
    app.state.nav_back.clear();
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::SelectRoom("dm".into()));
    app.dispatch(Action::Open("games".into()));
    // Behind "games" are "dm", the friends list and "dm" again; with "dm"
    // gone the arrow still has the screen to go to.
    app.state.rooms.retain(|room| room.id != "dm");
    assert!(app.state.can_go_back());
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.dm_screen, Some(DmScreen::Friends));
    assert!(!app.state.can_go_back());

    let mut app = connected();
    app.state.nav_back.clear();
    for turn in 0..80 {
        let screen = if turn % 2 == 0 {
            DmScreen::Friends
        } else {
            DmScreen::Requests
        };
        app.dispatch(Action::OpenDmScreen(screen));
        app.dispatch(Action::SelectRoom("dm".into()));
    }
    assert_eq!(app.state.nav_back.len(), 50);
}

#[test]
#[cfg(feature = "discord")]
fn back_and_forward_return_to_browse_channels() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    change_server(&mut app, |server| server.community = true);
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.state.nav_back.clear();
    app.dispatch(Action::BrowseChannels);
    assert!(app.state.browse.is_some());
    app.dispatch(Action::SelectRoom("discord:10:13".into()));
    assert!(app.state.browse.is_none());
    assert_eq!(
        app.state.nav_back,
        [
            HistoryPlace::Room("discord:10:11".into()),
            HistoryPlace::Browse("discord:10".into())
        ]
    );

    app.dispatch(Action::NavigateBack);
    let browse = app.state.browse.as_ref().expect("Browse Channels");
    assert_eq!(browse.server, "discord:10");
    assert_eq!(app.state.selected, None);
    assert!(app.state.can_go_back() && app.state.can_go_forward());
    app.dispatch(Action::NavigateBack);
    assert!(app.state.browse.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:11"));
    assert!(!app.state.can_go_back() && app.state.can_go_forward());
    app.dispatch(Action::NavigateForward);
    assert!(app.state.browse.is_some());
    app.dispatch(Action::NavigateForward);
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:13"));
    assert!(!app.state.can_go_forward());

    // A server that stops offering it takes it out of the arrows' reach.
    change_server(&mut app, |server| server.community = false);
    assert!(app.state.can_go_back(), "the first channel is still there");
    app.dispatch(Action::NavigateBack);
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:11"));
    assert!(!app.state.can_go_back());
}

#[test]
fn the_quick_switcher_lists_drafts_mentions_and_unreads_before_a_search() {
    use crate::application::SwitcherSection::{self, *};
    let mut app = connected();
    app.state.discord_linked = true;
    let set = |app: &mut Application, id: &str, change: fn(&mut ChatRoom)| {
        let room = app.state.rooms.iter_mut().find(|room| room.id == id);
        change(Arc::make_mut(room.unwrap()));
    };
    for id in ["dm", "general", "games", "lounge", "party-voice"] {
        set(&mut app, id, |room| {
            room.unread = 0;
            room.mentions = 0;
        });
    }
    set(&mut app, "lounge", |room| room.unread = 4);
    set(&mut app, "party-voice", |room| {
        room.unread = 1;
        room.muted = true;
    });
    set(&mut app, "dm", |room| {
        room.unread = 2;
        room.mentions = 1;
    });
    app.dispatch(Action::Open("general".into()));
    app.dispatch(Action::Open("games".into()));
    let listed = |app: &Application| -> Vec<(SwitcherSection, String)> {
        app.state
            .switcher_sections()
            .iter()
            .map(|(section, place)| (*section, place.name().to_owned()))
            .collect()
    };
    let effects = app.dispatch(Action::ToggleSwitcher);
    // Discord's drafts on disk are asked for, once.
    let asks = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(crate::chat::DiscordCommand::Drafts))
            )
        })
    };
    assert!(asks(&effects));
    let found = app.state.switcher_found;
    app.apply(Event::Draft {
        room: "lounge".into(),
        body: "see you there".into(),
    });
    assert!(app.state.switcher_found > found, "the list is made again");
    // Not the one open, games; a muted one isn't unread; one with mentions
    // isn't listed again as unread.
    assert_eq!(
        listed(&app),
        [
            (Previous, "general".to_owned()),
            (Previous, "DM".to_owned()),
            (Drafts, "Lounge".to_owned()),
            (Mentions, "DM".to_owned()),
            (Unread, "Lounge".to_owned()),
        ]
    );
    assert_eq!(
        app.state
            .switcher_places()
            .iter()
            .map(|place| place.name())
            .collect::<Vec<_>>(),
        ["general", "DM", "Lounge", "DM", "Lounge"]
    );
    app.dispatch(Action::ToggleSwitcher);
    assert!(!asks(&app.dispatch(Action::ToggleSwitcher)), "once");
}

#[test]
#[cfg(feature = "discord")]
fn server_boosts_take_a_conversations_place_and_name_who_gave_them() {
    use crate::chat::{BoostEvent, BoostWhat, ServerBoosts};
    const HOME: &str = "discord:10";
    let mut app = member_server(&["30"]);
    app.dispatch(Action::Navigate(Navigation::Server(HOME.into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let asked = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Discord(
                DiscordCommand::ServerBoosts { server })) if server == HOME)
        })
    };
    assert!(asked(&app.dispatch(Action::OpenBoosts)));
    assert_eq!(app.state.selected, None);
    assert!(!asked(&app.dispatch(Action::OpenBoosts)), "asked already");
    app.apply(Event::ServerBoosts {
        server: "discord:9".into(),
        result: Err("another server's".into()),
    });
    let page = |app: &Application| app.state.boosts_page.clone().expect("the page");
    assert!(page(&app).loading);
    app.apply(Event::ServerBoosts {
        server: HOME.into(),
        result: Ok(ServerBoosts {
            refused: None,
            read: 0,
            power_ups: vec![],
            spent: None,
            features: vec!["GUILD_TAGS_BADGE_PACK_PETS".into()],
            activity: vec![BoostEvent {
                user: "4".into(),
                name: "dave.outside".into(),
                color: None,
                gradient: None,
                what: BoostWhat::Gave,
                at: 1,
            }],
        }),
    });
    let shown = page(&app);
    assert!(!shown.loading && shown.available().is_none());
    assert!(shown.has("GUILD_TAGS_BADGE_PACK_") && !shown.has("GUILD_TAGS"));
    let line = &shown.found.as_ref().expect("read").activity[0];
    assert_eq!(line.color, Some(0x3498db), "Crew's");
    assert_ne!(line.name, "dave.outside", "as the server knows them");
    // One that fails leaves what's shown, and can be tried again.
    assert!(asked(&app.dispatch(Action::OpenBoosts)));
    app.apply(Event::ServerBoosts {
        server: HOME.into(),
        result: Err("no".into()),
    });
    assert!(page(&app).found.is_some() && page(&app).error.is_some());
    // What its boosts are spent on changed: read again, after a read under
    // way; another server's isn't.
    let changed = |server: &str| Event::BoostsChanged(Some(server.into()));
    assert!(!asked(&app.apply(changed("discord:9"))));
    assert!(asked(&app.apply(changed(HOME))));
    assert!(!asked(&app.apply(changed(HOME))), "one read at a time");
    let read = |app: &mut Application| {
        app.apply(Event::ServerBoosts {
            server: HOME.into(),
            result: Ok(ServerBoosts::default()),
        })
    };
    assert!(asked(&read(&mut app)));
    assert!(!asked(&read(&mut app)));
    app.dispatch(Action::NavigateBack);
    assert!(app.state.boosts_page.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:11"));
    app.dispatch(Action::NavigateForward);
    assert_eq!(page(&app).server, HOME);
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    assert!(app.state.boosts_page.is_none());
}
