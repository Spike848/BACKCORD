//! Discord servers: permissions, notifications, pins, search, invites and leaving.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn a_roles_menu_shows_their_pictures_and_emoji_where_the_server_may() {
    use backcord_discord::service::{Snapshot, Status};
    let app = |tier: u64| {
        let server = backcord_discord::ready::server(&serde_json::json!({
            "id": "10", "owner_id": "1",
            "properties": {"name": "Test", "premium_tier": tier},
            "roles": [
                {"id": "10", "name": "@everyone", "position": 0, "permissions": "0"},
                {"id": "20", "name": "Mods", "position": 2, "permissions": "0", "icon": "abc"},
                {"id": "30", "name": "Fire", "position": 1, "permissions": "0",
                 "unicode_emoji": "🔥"},
            ],
        }))
        .unwrap();
        let mut app = Application::default();
        app.apply(discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            servers: vec![MarkedServer {
                server: Arc::new(server),
                marks: Arc::default(),
            }],
            ..Default::default()
        }));
        app
    };
    let looks = |app: &Application| -> Vec<(Option<String>, Option<String>)> {
        app.server_roles("discord:10")
            .into_iter()
            .map(|role| (role.icon, role.emoji))
            .collect()
    };
    let boosted = looks(&app(2));
    assert!(
        boosted[0]
            .0
            .as_deref()
            .is_some_and(|url| url.contains("/role-icons/20/abc.webp"))
    );
    assert_eq!(boosted[1], (None, Some("🔥".to_owned())));
    assert_eq!(looks(&app(0)), [(None, None), (None, None)], "not boosted");
}

#[test]
#[cfg(feature = "discord")]
fn discord_servers_say_what_this_account_may_do() {
    use chat::Permission;
    let app = discord_server();
    let roles = app.server_roles("discord:10");
    let listed: Vec<_> = roles
        .iter()
        .map(|role| (role.name.as_str(), role.managed))
        .collect();
    assert_eq!(listed, [("Bot", true), ("Mods", false), ("Helpers", false)]);
    assert_eq!(roles[1].color, Some(0x3498db));
    assert_eq!(
        app.server_roles("discord:10:11"),
        roles,
        "a channel's server"
    );

    assert!(app.may("discord:10", Permission::Kick));
    assert!(app.may("discord:10", Permission::ManageRoles));
    assert!(!app.may("discord:10", Permission::Ban));
    assert!(app.may("discord:10:11", Permission::SendMessages));
    assert!(
        !app.may("discord:10:12", Permission::SendMessages),
        "#news's overwrite"
    );
    assert!(!app.may("discord:@me:30", Permission::Kick));
    assert!(!app.may("discord:20", Permission::ViewChannel), "unknown");

    assert!(app.outranks("discord:10", "2", &["30".into()]));
    assert!(!app.outranks("discord:10", "3", &["40".into()]));
    assert!(!app.outranks("discord:10", "99", &[]), "the owner");
    assert!(!app.outranks("discord:10", "1", &[]), "herself");
    assert!(app.may_grant("discord:10", "30"));
    assert!(!app.may_grant("discord:10", "20"), "her own level");
    assert!(!app.may_grant("discord:10", "40"), "managed");
    assert!(!app.may_grant("discord:10", "10"), "@everyone");
}

#[test]
#[cfg(feature = "discord")]
fn discord_servers_and_channels_say_how_they_notify() {
    let app = discord_server();
    let server = app.server_notifications("discord:10").unwrap();
    assert_eq!(
        server.own,
        chat::Notifications {
            muted: false,
            muted_until: None,
            level: None,
            inherited: chat::NotifyLevel::Mentions,
        },
        "the server's default"
    );
    assert!(server.hide_muted && server.suppress_roles && !server.suppress_everyone);
    let news = app.notifications("discord:10:12").unwrap();
    assert!(news.muted && news.muted_until.is_some());
    assert_eq!(news.level, Some(chat::NotifyLevel::Nothing));
    assert_eq!(news.inherited, chat::NotifyLevel::All, "its category's");
    let general = app.notifications("discord:10:11").unwrap();
    assert_eq!(
        (general.muted, general.level, general.inherited),
        (false, None, chat::NotifyLevel::All)
    );
    let category = app.notifications("discord:10:4").unwrap();
    assert_eq!(
        (category.level, category.inherited),
        (Some(chat::NotifyLevel::All), chat::NotifyLevel::Mentions)
    );
    assert!(app.server_notifications("discord:10:11").is_none());
    assert!(app.notifications("discord:20").is_none());

    // A muted channel shows faint.
    let muted = |id: &str| {
        app.state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .unwrap()
            .muted
    };
    assert!(muted("discord:10:12"));
    assert!(!muted("discord:10:11"));
}

#[test]
#[cfg(feature = "discord")]
fn notification_settings_list_a_servers_channels_under_their_categories() {
    let mut app = discord_server();
    let places = app.notification_places("discord:10");
    let at = |room: &str| {
        places
            .iter()
            .position(|place| place.room == room)
            .unwrap_or_else(|| panic!("no {room}"))
    };
    let category = &places[at("discord:10:4")];
    assert!(category.category && category.overridden && category.channels > 0);
    assert!(places[at("discord:10:12")].overridden, "muted, Nothing");
    assert!(!places[at("discord:10:11")].overridden);
    // Each channel in a category comes after it, named by it.
    for place in places.iter().filter(|place| place.under.is_some()) {
        let parent = places
            .iter()
            .position(|other| other.category && Some(&other.name) == place.under.as_ref())
            .expect("its category listed");
        assert!(parent < at(&place.room), "{}", place.room);
    }
    assert!(app.notification_places("discord:20").is_empty());

    app.dispatch(Action::OpenNotificationSettings("discord:10".into()));
    assert_eq!(
        app.state.notification_settings.as_deref(),
        Some("discord:10")
    );
    assert!(app.state.dialog_open());
    app.dispatch(Action::CloseNotificationSettings);
    assert!(app.state.notification_settings.is_none());
    app.dispatch(Action::OpenNotificationSettings("discord:10:11".into()));
    assert!(
        app.state.notification_settings.is_none(),
        "a channel has none"
    );
}

/// Mute All Servers leaves out those muted for good already, not one muted
/// for a while; Unmute All those not muted.
#[test]
#[cfg(feature = "discord")]
fn muting_every_server_skips_those_already_so() {
    use chat::Muting;
    let mut app = discord_server();
    let mut muted = |muted, until| {
        change_marks(&mut app, |_, marks| {
            let mut settings =
                backcord_discord::notifications::Notifications::clone(&marks.notifications);
            settings.mute = backcord_discord::notifications::Mute { muted, until };
            marks.notifications = Arc::new(settings);
        });
        [Muting::Always, Muting::Off].map(|muting| app.servers_to_mute(muting).len())
    };
    assert_eq!(muted(false, None), [1, 0]);
    assert_eq!(muted(true, None), [0, 1]);
    assert_eq!(muted(true, Some(crate::clock::now_ms() + 60_000)), [1, 1]);
}

#[test]
#[cfg(feature = "discord")]
fn discord_notification_changes_go_to_servers_and_channels() {
    use chat::{Muting, NotificationChange};
    let mut app = discord_server();
    let mut change = |place: &str, change| {
        app.dispatch(Action::ChangeNotifications {
            place: place.into(),
            change,
        })
    };
    let mute = NotificationChange::Mute(Muting::Minutes(15));
    assert!(matches!(
        change("discord:10", mute).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Notifications { place, change, flags: None }))]
            if place == "discord:10" && *change == mute
    ));
    assert_eq!(
        change("discord:10:11", NotificationChange::Level(None)).len(),
        1
    );
    assert_eq!(
        change("discord:10", NotificationChange::HideMuted(false)).len(),
        1
    );
    assert!(
        change("discord:10:11", NotificationChange::SuppressRoles(true)).is_empty(),
        "the server's own"
    );
    assert!(
        change("discord:@me:30", mute).is_empty(),
        "a DM mutes from its menu"
    );
    assert!(change("!room:example.org", mute).is_empty());
    // "@mentions + Unreads" writes Only @mentions with the unread flag, any
    // other level without it; the server's other switches are its own, and
    // only a channel's override is taken off.
    let flags = |effects: Vec<Effect>| match effects.as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::Notifications { flags, .. }))] => *flags,
        _ => panic!("expected one notification change, got {}", effects.len()),
    };
    let hybrid = NotificationChange::Level(Some(chat::NotifyLevel::Hybrid));
    assert_eq!(flags(change("discord:10", hybrid)), Some(1 << 11));
    assert_eq!(flags(change("discord:10:11", hybrid)), Some(1 << 10));
    assert_eq!(
        flags(change("discord:10:11", NotificationChange::Level(None))),
        Some(0)
    );
    assert_eq!(
        flags(change("discord:10:11", NotificationChange::Clear)),
        Some(0)
    );
    assert!(change("discord:10", NotificationChange::Clear).is_empty());
    for switch in [
        NotificationChange::SuppressHighlights(true),
        NotificationChange::MuteEvents(true),
        NotificationChange::MobilePush(false),
    ] {
        assert_eq!(flags(change("discord:10", switch)), None);
        assert!(
            change("discord:10:11", switch).is_empty(),
            "the server's own"
        );
    }
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Connecting,
        ..Default::default()
    }));
    assert!(
        app.dispatch(Action::ChangeNotifications {
            place: "discord:10".into(),
            change: mute,
        })
        .is_empty(),
        "while Discord is away"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_server_set_to_hide_muted_channels_lists_only_those_it_needs() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let listed = |app: &Application| {
        app.state
            .scoped_rooms()
            .map(|room| room.name.clone())
            .collect::<Vec<_>>()
    };
    // #news is muted; #memes is too, but mentions her.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert_eq!(listed(&app), ["general", "memes", "Lounge"]);
    // The open one stays.
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert_eq!(listed(&app), ["general", "news", "memes", "Lounge"]);
}

#[test]
#[cfg(feature = "discord")]
fn server_channels_list_their_pins_and_search_them() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let general = "discord:10:11".to_owned();
    app.dispatch(Action::SelectRoom(general.clone()));
    assert!(matches!(
        app.dispatch(Action::ShowPins(true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Pins { room }))] if *room == general
    ));
    // A search looks through the whole server, as Discord's does.
    assert!(matches!(
        app.dispatch(Action::Search("plan".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Search { place, offset: 0, .. }))]
            if place == "discord:10"
    ));
    // A voice channel has neither.
    app.dispatch(Action::Open("discord:10:14".into()));
    assert!(app.state.conversation_that(|can| can.pins).is_none());
    assert!(app.dispatch(Action::ShowPins(true)).is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn server_channels_and_categories_offer_their_notifications() {
    let app = discord_server();
    let notifying = [MenuChoice::ChannelMute, MenuChoice::ChannelNotifications];
    let offers = |id: &str| {
        let choices = app.state.menu_choices(id);
        notifying.iter().all(|choice| choices.contains(choice))
    };
    assert!(offers("discord:10:11"));
    assert!(
        offers("discord:10:12"),
        "a channel muted with its own level"
    );
    assert!(!offers("discord:10:14"), "a voice channel");
    assert_eq!(
        app.state.menu_choices("discord:10:4"),
        notifying,
        "a category, by the room id its heading's menu names"
    );
    assert!(!offers("discord:10"), "the server");
    assert!(app.state.menu_choices("discord:20:4").is_empty(), "unknown");
    assert_eq!(
        app.category_of("discord:10:11").as_deref(),
        Some("discord:10:4")
    );
    assert_eq!(
        app.category_of("discord:10:4"),
        None,
        "a category is in none"
    );
    assert_eq!(app.category_of("discord:@me:30"), None);
}

#[test]
#[cfg(feature = "discord")]
fn the_open_channel_keeps_its_topic_till_another_opens() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let topic = Arc::new(chat::Topic {
        body: "Plans, and **rules**".into(),
        ..Default::default()
    });
    app.apply(Event::Topic {
        room: "discord:10:13".into(),
        topic: Some(topic.clone()),
    });
    assert!(app.state.topic.is_none(), "another channel's");
    app.apply(Event::Topic {
        room: "discord:10:11".into(),
        topic: Some(topic.clone()),
    });
    assert!(
        app.state
            .topic
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(shown, &topic))
    );
    app.apply(Event::Topic {
        room: "discord:10:11".into(),
        topic: None,
    });
    assert!(app.state.topic.is_none(), "taken away");
    app.apply(Event::Topic {
        room: "discord:10:11".into(),
        topic: Some(topic),
    });
    app.dispatch(Action::SelectRoom("discord:10:13".into()));
    assert!(app.state.topic.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_server_search_stays_open_in_its_channels_and_jumps_into_them() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.dispatch(Action::Search("plan".into()));
    let hit = |room: &str, item: &str| chat::SearchHit {
        room: room.into(),
        message: message(item, false),
        thread: None,
    };
    app.apply(Event::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: chat::SearchSort::Newest,
        offset: 0,
        result: Ok(chat::Searched::Page {
            total: 2,
            hits: vec![hit("discord:10:13", "d:7"), hit("discord:10:11", "d:5")],
            words: "plan".into(),
            indexing_older: false,
        }),
    });
    assert_eq!(app.state.search_shown().unwrap().results.len(), 2);

    // A result in #general, open, jumps there at once.
    app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![message("d:5", false).into()],
    });
    app.dispatch(Action::JumpInRoom {
        room: "discord:10:11".into(),
        item: "d:5".into(),
    });
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:11"));
    assert_eq!(
        app.state.jump.as_ref().map(|(item, _)| item.as_str()),
        Some("d:5")
    );

    // One in #memes, unread since "d:3", opens it on the messages around
    // the result, the search staying.
    let effects = app.dispatch(Action::JumpInRoom {
        room: "discord:10:13".into(),
        item: "d:8".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [.., Effect::Backend(Command::Around { room, item })]
            if room == "discord:10:13" && item == "d:8"
    ));
    assert!(
        app.state.search_shown().is_some(),
        "the server's search stays"
    );
    let unread_jumps = app.state.unread_jump;
    let around = |app: &mut Application, items: &[&str]| {
        app.apply(window("discord:10:13", chat::Direction::Around, false));
        let messages = items.iter().map(|item| message(item, false)).collect();
        app.apply(Event::Timeline {
            room: "discord:10:13".into(),
            messages: timeline(messages),
        })
    };
    // A window that doesn't reach the last read message stays: the result
    // shows rather than the messages around "d:3".
    let effects = around(&mut app, &["d:7", "d:8", "d:9"]);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Around { .. })))
    );
    assert_eq!(
        app.state.jump.as_ref().map(|(item, _)| item.as_str()),
        Some("d:8")
    );
    assert_eq!(app.state.first_unread.as_deref(), Some("d:7"));
    // One that reaches it shows the "New" divider without scrolling to it.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.dispatch(Action::JumpInRoom {
        room: "discord:10:13".into(),
        item: "d:8".into(),
    });
    around(&mut app, &["d:3", "d:4", "d:8", "d:9"]);
    assert_eq!(
        app.state.jump.as_ref().map(|(item, _)| item.as_str()),
        Some("d:8")
    );
    assert_eq!(app.state.first_unread.as_deref(), Some("d:4"));
    assert_eq!(
        app.state.unread_jump, unread_jumps,
        "the \"New\" divider doesn't take the view from it"
    );

    // A voice channel can't search, so it closes the search.
    app.dispatch(Action::Open("discord:10:14".into()));
    assert!(app.state.search.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_discord_servers_menu_and_header_offer_its_notifications() {
    use MenuChoice::*;
    let mut app = discord_server();
    assert_eq!(
        app.menu_choices("discord:10"),
        [
            MarkRead,
            MuteServer,
            ServerNotifications,
            HideMuted,
            // Her role manages roles.
            ServerSettings,
            PrivacySettings,
            EditServerProfile,
            LeaveServer,
            CopyLink,
            CopyId
        ]
    );
    assert_eq!(
        app.header_choices("discord:10"),
        [
            ServerSettings,
            ServerNotifications,
            PrivacySettings,
            EditServerProfile,
            HideMuted,
            LeaveServer,
            CopyId
        ],
        "the header's dropdown lists the menu's choices in its own order"
    );
    assert!(app.header_choices("discord:10:11").is_empty());
    assert_eq!(
        app.state.menu_choices("discord:10:11"),
        [ChannelMute, ChannelNotifications, CopyLink, CopyId]
    );
    assert_eq!(
        app.menu_choices("discord:10:11"),
        [
            PinChannel,
            CopyLink,
            ChannelMute,
            ChannelNotifications,
            // Her role may manage its permissions.
            EditChannel,
            CopyId
        ],
        "a channel's menu is a conversation's, with pinning it, and its \
         notifications after its link"
    );

    change_marks(&mut app, |_, marks| {
        let mut settings =
            backcord_discord::notifications::Notifications::clone(&marks.notifications);
        settings.mute = backcord_discord::notifications::Mute {
            muted: true,
            until: None,
        };
        marks.notifications = Arc::new(settings);
    });
    assert_eq!(app.menu_choices("discord:10")[1], UnmuteServer);

    // Discord takes no changes while it's away, so they aren't offered.
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Connecting,
        ..backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap())
    }));
    assert_eq!(app.menu_choices("discord:10"), [MarkRead, CopyLink, CopyId]);
    assert_eq!(
        app.header_choices("discord:10"),
        [CopyId],
        "the header's dropdown keeps Copy Server ID, which changes nothing"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_discord_category_has_a_menu_that_marks_its_channels_read() {
    use MenuChoice::*;
    let mut app = discord_server();
    assert!(app.state.is_category("discord:10:4"));
    assert!(!app.state.is_category("discord:10:11"));
    assert!(!app.state.is_category("discord:10"));
    assert_eq!(
        app.category_of("discord:10:12").as_deref(),
        Some("discord:10:4")
    );
    assert_eq!(app.category_of("discord:10:4"), None);
    // #memes mentions her; the header's notification choices sit between.
    assert_eq!(
        app.menu_choices("discord:10:4"),
        [
            MarkRead,
            CollapseAllCategories,
            ChannelMute,
            ChannelNotifications,
            EditChannel,
            CopyId
        ]
    );
    assert!(matches!(
        app.dispatch(Action::MarkRead("discord:10:4".into())).as_slice(),
        [Effect::Backend(Command::MarkRead { room, .. })] if room == "discord:10:13"
    ));
    change_marks(&mut app, |server, marks| {
        for channel in &server.text_channels {
            marks.channel_mut(server, &channel.id).unwrap().mentions = 0;
        }
    });
    assert_eq!(
        app.menu_choices("discord:10:4"),
        [
            CollapseAllCategories,
            ChannelMute,
            ChannelNotifications,
            EditChannel,
            CopyId
        ]
    );
    assert!(
        app.dispatch(Action::MarkRead("discord:10:4".into()))
            .is_empty()
    );
}

/// With a thread open, the server's invite lands people in the thread's
/// channel: Discord makes none to a thread.
#[test]
#[cfg(feature = "discord")]
fn a_servers_invite_with_a_thread_open_goes_to_its_channel() {
    use backcord_discord::ready::{Channel, Thread, permission};
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::VIEW_CHANNEL | permission::CREATE_INSTANT_INVITE;
        server.put_role(
            &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                            "permissions": bits.to_string()}),
        );
        server.threads.push(Channel {
            id: "30".into(),
            name: "Plans".into(),
            parent: Some("12".into()),
            thread: Some(Box::new(Thread {
                joined: true,
                ..Default::default()
            })),
            ..Default::default()
        });
    });
    app.state.selected = Some("discord:10:30".into());
    assert!(app.state.selected_room().is_some(), "the thread is listed");
    assert_eq!(
        app.invite_channel("discord:10").as_deref(),
        Some("discord:10:12"),
        "not the server's first channel, nor the thread"
    );
}

/// An Activity is joined in Discord in the browser, or the notice says
/// why not in Discord's words, and its invite dialog makes an invite of
/// `target_type` 2 to it.
#[test]
#[cfg(feature = "discord")]
fn an_activity_opens_in_discord_or_says_why_not_and_is_invited_to() {
    use backcord_discord::ready::permission;
    let mut app = discord_server();
    let room = "discord:10:11";
    assert!(app.dispatch(Action::JoinActivity(room.into())).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("You do not have permissions to use Activities in this channel.")
    );
    assert!(
        app.dispatch(Action::InviteToActivity {
            room: room.into(),
            application: "77".into(),
        })
        .is_empty()
    );
    assert!(app.state.invite.is_none());
    change_server(&mut app, |server| {
        let bits = permission::VIEW_CHANNEL
            | permission::SEND_MESSAGES
            | permission::CREATE_INSTANT_INVITE
            | permission::USE_EMBEDDED_ACTIVITIES;
        server.put_role(
            &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(matches!(
        app.dispatch(Action::JoinActivity(room.into())).as_slice(),
        [Effect::OpenPage(page)] if page == "https://discord.com/channels/10/11"
    ));
    let effects = app.dispatch(Action::InviteToActivity {
        room: room.into(),
        application: "77".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateActivityInvite {
            room: made, application, max_age: 604_800, max_uses: 0, ..
        }))] if made == room && application == "77"
    ));
    let invite = app.state.invite.clone().unwrap();
    assert_eq!(invite.activity.as_deref(), Some("77"));
    app.apply(Event::InviteMade {
        room: room.into(),
        ask: 1,
        result: Ok("play".into()),
    });
    assert_eq!(
        app.state.invite.as_ref().unwrap().link.as_deref(),
        Some("https://discord.gg/play")
    );
}

#[test]
#[cfg(feature = "discord")]
fn discord_invites_go_to_a_channel_this_account_may_invite_to() {
    use MenuChoice::*;
    use backcord_discord::ready::permission;
    let mut app = discord_server();
    assert!(
        !app.menu_choices("discord:10").contains(&Invite),
        "nobody may"
    );
    assert!(
        app.dispatch(Action::OpenInvite("discord:10".into()))
            .is_empty()
    );
    change_server(&mut app, |server| {
        let bits = permission::VIEW_CHANNEL
            | permission::SEND_MESSAGES
            | permission::CREATE_INSTANT_INVITE;
        server.put_role(
            &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                            "permissions": bits.to_string()}),
        );
    });
    assert_eq!(app.menu_choices("discord:10")[1], Invite);
    assert_eq!(app.header_choices("discord:10")[0], Invite);
    assert_eq!(
        app.menu_choices("discord:10:11"),
        [
            Invite,
            PinChannel,
            CopyLink,
            ChannelMute,
            ChannelNotifications,
            // Her role may manage its permissions.
            EditChannel,
            CopyId
        ],
        "inviting to a channel comes before pinning it and its link"
    );
    assert!(
        !app.menu_choices("discord:10:4").contains(&Invite),
        "a category"
    );

    // The server's first channel, or the open one.
    assert_eq!(
        app.invite_channel("discord:10").as_deref(),
        Some("discord:10:11")
    );
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert_eq!(
        app.invite_channel("discord:10").as_deref(),
        Some("discord:10:12")
    );

    let effects = app.dispatch(Action::OpenInvite("discord:10".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateInvite { room, max_age: 604_800, max_uses: 0, temporary: false, guest: false, .. }))]
            if room == "discord:10:12"
    ));
    let invite = app.state.invite.clone().unwrap();
    assert_eq!(
        (invite.server.as_str(), invite.channel.as_str()),
        ("Test", "news")
    );
    assert!(invite.making && invite.link.is_none());
    assert!(
        app.dispatch(Action::MakeInvite {
            max_age: 3600,
            max_uses: 5,
            temporary: true,
            guest: false,
        })
        .is_empty(),
        "one link at a time"
    );
    app.apply(Event::InviteMade {
        room: "discord:10:11".into(),
        ask: 1,
        result: Ok("elsewhere".into()),
    });
    assert!(
        app.state.invite.as_ref().unwrap().link.is_none(),
        "another channel's"
    );
    app.apply(Event::InviteMade {
        room: "discord:10:12".into(),
        ask: 1,
        result: Ok("abc123".into()),
    });
    let invite = app.state.invite.clone().unwrap();
    assert_eq!(invite.link.as_deref(), Some("https://discord.gg/abc123"));
    assert!(!invite.making);

    assert!(
        app.dispatch(Action::MakeInvite {
            max_age: 99,
            max_uses: 0,
            temporary: false,
            guest: false,
        })
        .is_empty(),
        "only Discord's choices"
    );
    assert!(matches!(
        app.dispatch(Action::MakeInvite {
            max_age: 3600,
            max_uses: 5,
            temporary: true,
            guest: false,
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::CreateInvite {
                max_age: 3600,
                max_uses: 5,
                temporary: true,
                ..
            }
        ))]
    ));
    app.apply(Event::InviteMade {
        room: "discord:10:12".into(),
        ask: 2,
        result: Err("Could not make an invite: no".into()),
    });
    let invite = app.state.invite.clone().unwrap();
    assert_eq!(
        invite.error.as_deref(),
        Some("Could not make an invite: no")
    );
    assert_eq!(
        invite.link.as_deref(),
        Some("https://discord.gg/abc123"),
        "the last one stays"
    );
    assert_eq!(
        (invite.max_age, invite.max_uses, invite.temporary),
        (604_800, 0, false),
        "and the dialog says how that one works"
    );
    app.dispatch(Action::CloseInvite);
    assert!(app.state.invite.is_none());
    // Opened again, it takes only its own link, not a late earlier one.
    app.dispatch(Action::OpenInvite("discord:10".into()));
    for (ask, link) in [(2, None), (3, Some("https://discord.gg/own"))] {
        app.apply(Event::InviteMade {
            room: "discord:10:12".into(),
            ask,
            result: Ok("own".into()),
        });
        assert_eq!(app.state.invite.as_ref().unwrap().link.as_deref(), link);
    }
}

#[test]
#[cfg(feature = "discord")]
fn leaving_a_discord_server_asks_first_and_is_not_for_its_owner() {
    use MenuChoice::*;
    let mut app = discord_server();
    let server = "discord:10".to_owned();
    app.dispatch(Action::Navigate(Navigation::Server(server.clone())));
    assert!(
        app.dispatch(Action::AskLeaveServer(server.clone()))
            .is_empty()
    );
    let dialog = app.state.leave.clone().unwrap();
    assert_eq!(
        (dialog.place.as_str(), dialog.name.as_str()),
        ("discord:10", "Test")
    );
    assert!(matches!(
        app.dispatch(Action::Leave).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::LeaveServer { server }))] if server == "discord:10"
    ));
    assert!(app.dispatch(Action::Leave).is_empty(), "once");
    app.apply(Event::Left {
        place: server.clone(),
        result: Err("Couldn't leave the server: no".into()),
    });
    let dialog = app.state.leave.clone().unwrap();
    assert!(!dialog.leaving);
    assert_eq!(
        dialog.error.as_deref(),
        Some("Couldn't leave the server: no")
    );
    app.dispatch(Action::Leave);
    app.apply(Event::Left {
        place: server.clone(),
        result: Ok(()),
    });
    assert!(app.state.leave.is_none());
    // Its GUILD_DELETE takes it out of the list, and BACKCORD back to the DMs.
    app.apply(discord_event(backcord_discord::service::Snapshot {
        servers: vec![],
        ..backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap())
    }));
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert!(app.state.servers.iter().all(|known| known.id != server));

    // Its owner may not; Discord asks them to hand it on or delete it.
    let mut app = discord_server();
    change_server(&mut app, |known| known.owner_id = Some("1".into()));
    assert!(!app.menu_choices("discord:10").contains(&LeaveServer));
    assert!(!app.header_choices("discord:10").contains(&LeaveServer));
    assert!(
        app.dispatch(Action::AskLeaveServer("discord:10".into()))
            .is_empty()
    );
    assert!(app.state.leave.is_none());
}

/// Server 10 as counted, if a message was `found` there.
#[cfg(feature = "discord")]
fn counted_here(found: bool) -> Vec<CountedServer> {
    found
        .then(|| CountedServer {
            server: "discord:10".into(),
            before_id: 500,
        })
        .into_iter()
        .collect()
}

/// The count of what's asked for of server 10, ended with `messages`.
#[cfg(feature = "discord")]
fn counted(app: &mut Application, messages: u64) {
    app.dispatch(Action::WipeServers(ServerWipeInput::Pick(
        "discord:10".into(),
    )));
    let effects = app.dispatch(Action::WipeServers(ServerWipeInput::Count));
    let [Effect::Backend(Command::Discord(DiscordCommand::CountInServers { ask, plan }))] =
        effects.as_slice()
    else {
        panic!("expected a count");
    };
    assert_eq!(plan.user, "1");
    assert_eq!(plan.servers, ["discord:10"]);
    app.apply(Event::CountedInServers(ServerCounts {
        ask: *ask,
        done: 1,
        messages,
        counted: counted_here(messages > 0),
        ended: true,
        ..ServerCounts::default()
    }));
}

#[test]
#[cfg(feature = "discord")]
fn deleting_in_servers_starts_only_after_a_count_of_the_same_plan() {
    let start = || Action::WipeServers(ServerWipeInput::Start);
    let mut app = discord_server();
    app.state.discord_online = true;
    assert!(app.dispatch(start()).is_empty(), "nothing was counted");

    counted(&mut app, 3);
    // Any change to what's asked for forgets the count.
    app.dispatch(Action::WipeServers(ServerWipeInput::Words("cat".into())));
    assert!(app.state.wipe_servers.count.is_none());
    assert!(app.dispatch(start()).is_empty(), "that isn't what counted");

    // Nor does a count going on do, which the change stops.
    app.dispatch(Action::WipeServers(ServerWipeInput::Count));
    assert!(app.dispatch(start()).is_empty(), "it hasn't ended");
    assert!(matches!(
        app.dispatch(Action::WipeServers(ServerWipeInput::Files(true)))
            .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopCountInServers
        ))]
    ));
    // A day that can't be read counts nothing at all.
    app.dispatch(Action::WipeServers(ServerWipeInput::From(
        "1/2/2020".into(),
    )));
    assert!(
        app.dispatch(Action::WipeServers(ServerWipeInput::Count))
            .is_empty()
    );
    app.dispatch(Action::WipeServers(ServerWipeInput::From(String::new())));

    // Picked again it's unticked, so once more.
    app.dispatch(Action::WipeServers(ServerWipeInput::Pick(
        "discord:10".into(),
    )));
    counted(&mut app, 0);
    assert!(
        app.dispatch(start()).is_empty(),
        "there's nothing to delete"
    );
    app.dispatch(Action::WipeServers(ServerWipeInput::All(false)));
    counted(&mut app, 3);
    let effects = app.dispatch(start());
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::WipeServers(queue)))]
            if queue.user == "1"
                && queue.left == counted_here(true)
                && queue.filter.words == ["cat"]
                && queue.filter.files
                && queue.filter.skip_pinned
    ));
    assert!(app.dispatch(start()).is_empty(), "one at a time");
}

#[test]
#[cfg(feature = "discord")]
fn deleting_in_servers_names_what_it_missed_and_stops_with_the_account() {
    let input = |input| Action::WipeServers(input);
    let mut app = discord_server();
    app.state.discord_online = true;
    counted(&mut app, 3);
    app.dispatch(input(ServerWipeInput::Start));
    let run = app.state.wipe_servers.run.as_ref().unwrap().run;
    // Another run's report, still ending, isn't its own.
    app.apply(Event::WipedServers(ServerReport {
        run: run + 1,
        ended: true,
        ..ServerReport::default()
    }));
    assert!(app.state.wipe_servers.busy());
    app.apply(Event::WipedServers(ServerReport {
        run,
        total: 1,
        done: 1,
        deleted: 2,
        refused: 1,
        missed: vec![ServerMiss {
            server: "discord:10".into(),
            channels: vec!["12".into(), "99".into()],
            messages: 1,
            why: MissedWhy::Messages,
        }],
        ended: true,
        ..ServerReport::default()
    }));
    let ended = app.state.wipe_servers.run.clone().unwrap();
    assert!(!ended.running() && !ended.paused());
    assert_eq!(ended.missed[0].server, "Test");
    assert_eq!(ended.missed[0].channels, ["news", "99"]);

    // The backend stopping pauses it, and Cancel forgets what's left.
    let again = |app: &mut Application| {
        app.state.discord_online = true;
        app.dispatch(Action::WipeServers(ServerWipeInput::All(false)));
        counted(app, 3);
        app.dispatch(Action::WipeServers(ServerWipeInput::Start));
    };
    again(&mut app);
    app.stopped();
    assert!(app.state.wipe_servers.run.as_ref().unwrap().paused());
    assert!(matches!(
        app.dispatch(input(ServerWipeInput::Stop)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopWipeServers { user, keep: false }
        ))] if user == "1"
    ));
    assert!(app.state.wipe_servers.run.is_none());

    // The account going stops it, and keeps what's left for its return.
    again(&mut app);
    assert!(app.stop_every_deletion().iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::StopWipeServers {
            keep: true,
            ..
        }))
    )));
    assert_eq!(app.state.wipe_servers, ServersWipe::default());
    assert_eq!(
        app.servers_asked, app.state.discord_user,
        "the account's last snapshots don't start it again"
    );
}

/// A server Discord couldn't search is named, and the run goes only through
/// those it could.
#[test]
#[cfg(feature = "discord")]
fn deleting_in_servers_leaves_out_what_was_not_counted() {
    let mut app = discord_server();
    app.state.discord_online = true;
    let missed = || {
        vec![ServerMiss {
            server: "discord:10".into(),
            channels: vec![],
            messages: 0,
            why: MissedWhy::Indexing,
        }]
    };
    let count = |app: &mut Application, counted: Vec<CountedServer>| {
        app.dispatch(Action::WipeServers(ServerWipeInput::All(true)));
        app.dispatch(Action::WipeServers(ServerWipeInput::Count));
        let ask = app.state.wipe_servers.count.as_ref().unwrap().ask;
        app.apply(Event::CountedInServers(ServerCounts {
            ask,
            done: 2,
            messages: 3 * counted.len() as u64,
            counted,
            missed: missed(),
            ended: true,
            ..ServerCounts::default()
        }));
    };
    count(&mut app, vec![]);
    let shown = app.state.wipe_servers.count.clone().unwrap();
    assert_eq!(shown.missed[0].server, "Test", "it says which");
    assert!(!app.state.wipe_servers.ready());

    let other = CountedServer {
        server: "discord:20".into(),
        before_id: 9,
    };
    count(&mut app, vec![other.clone()]);
    let effects = app.dispatch(Action::WipeServers(ServerWipeInput::Start));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::WipeServers(queue)))]
            if queue.left == [other] && queue.total == 1
    ));
}

/// The big deletions are the main window's: a chat window neither starts
/// them nor goes on with one. Another window's, stopped anywhere, is said to
/// have stopped, and one going on elsewhere can still be cancelled here.
#[test]
#[cfg(feature = "discord")]
fn big_deletions_are_one_windows() {
    let mut app = discord_server();
    app.state.discord_online = true;
    counted(&mut app, 3);
    app.dispatch(Action::WipeServers(ServerWipeInput::Start));
    let run = app.state.wipe_servers.run.as_ref().unwrap().run;
    app.apply(Event::WipedServers(ServerReport {
        run,
        ended: true,
        error: Some(WIPE_ELSEWHERE.into()),
        ..ServerReport::default()
    }));
    assert!(app.state.wipe_servers.run.as_ref().unwrap().paused());
    assert!(matches!(
        app.dispatch(Action::WipeServers(ServerWipeInput::Stop))
            .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopWipeServers { keep: false, .. }
        ))]
    ));

    app.dispatch(Action::WipeServers(ServerWipeInput::All(false)));
    counted(&mut app, 3);
    app.dispatch(Action::WipeServers(ServerWipeInput::Start));
    let run = app.state.wipe_servers.run.as_ref().unwrap().run;
    app.apply(Event::WipedServers(ServerReport {
        run,
        ended: true,
        stopped: true,
        ..ServerReport::default()
    }));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Delete my messages in servers stopped: 0 messages deleted")
    );

    app.wipe_asked = None;
    app.servers_asked = None;
    scheduled::AS_CHAT_WINDOW.set(true);
    let resumed = [app.resume_wipe(), app.resume_in_servers()];
    let asked = (app.wipe_asked.clone(), app.servers_asked.clone());
    let begun = [
        app.dispatch(Action::WipeServers(ServerWipeInput::Count)),
        app.dispatch(Action::WipeDms(WipeInput::Start)),
    ];
    scheduled::AS_CHAT_WINDOW.set(false);
    assert!(resumed.iter().chain(&begun).all(Vec::is_empty));
    assert_eq!(asked, (None, None), "it didn't even look for one");
    assert!(app.state.wipe_dms.is_none());
}
