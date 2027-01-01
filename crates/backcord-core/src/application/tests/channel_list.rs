//! A server's channel list: pinned and followed channels, Browse Channels, and making and changing channels.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn server_channels_pin_to_the_top_as_discords_client_pins_them() {
    use MenuChoice::*;
    use backcord_discord::notifications::Override;
    let mut app = discord_server();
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
        "pinning comes before the link, and notifications after"
    );
    assert!(
        app.menu_choices("discord:10:14").contains(&PinChannel),
        "a voice channel"
    );
    assert!(
        !app.menu_choices("discord:10:4").contains(&PinChannel),
        "a category"
    );
    assert!(
        app.dispatch(Action::PinChannel {
            room: "discord:10:11".into(),
            pinned: false,
        })
        .is_empty(),
        "it isn't pinned"
    );

    // A channel without an override pins with the opt-in flag too; one with
    // keeps its other flags.
    let pin = |app: &mut Application, room: &str, pinned| {
        let effects = app.dispatch(Action::PinChannel {
            room: room.into(),
            pinned,
        });
        match effects.as_slice() {
            [
                Effect::Backend(Command::Discord(DiscordCommand::PinChannel { room: sent, flags })),
            ] if sent == room => *flags,
            other => panic!("{} effects", other.len()),
        }
    };
    assert_eq!(pin(&mut app, "discord:10:13", true), 6144);
    assert!(
        !app.channel_pinned("discord:10:13"),
        "not before Discord says so"
    );

    // Discord's word: Lounge, a voice channel, lists after #memes and
    // #news, by position, though it came first.
    change_marks(&mut app, |_, marks| {
        let mut settings =
            backcord_discord::notifications::Notifications::clone(&marks.notifications);
        for (channel, flags) in [("14", 6144), ("13", 6144), ("12", 2048 | 1024)] {
            let known = settings.overrides.entry(channel.into()).or_default();
            *known = Override { flags, ..*known };
        }
        marks.notifications = Arc::new(settings);
    });
    assert_eq!(
        app.state.servers[0].pinned,
        ["discord:10:12", "discord:10:13", "discord:10:14"]
    );
    assert!(app.menu_choices("discord:10:13").contains(&UnpinChannel));
    assert_eq!(pin(&mut app, "discord:10:13", false), 4096);
    assert_eq!(
        pin(&mut app, "discord:10:12", false),
        1024,
        "its other flags stay"
    );
    assert!(
        app.dispatch(Action::PinChannel {
            room: "discord:10:13".into(),
            pinned: true,
        })
        .is_empty(),
        "already pinned"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_community_server_lists_only_the_channels_followed_as_discords_client_does() {
    use MenuChoice::*;
    use backcord_discord::notifications::Override;
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let listed = |app: &Application| {
        app.state
            .scoped_rooms()
            .map(|room| room.name.clone())
            .collect::<Vec<_>>()
    };
    let settings = |app: &mut Application, server_flags: u64, flags: &[(&str, u64)]| {
        let flags: Vec<(String, u64)> = flags
            .iter()
            .map(|(channel, flags)| ((*channel).to_owned(), *flags))
            .collect();
        change_server(app, |server| server.community = true);
        change_marks(app, move |_, marks| {
            let mut settings =
                backcord_discord::notifications::Notifications::clone(&marks.notifications);
            // Muted channels show, to see only what following hides.
            settings.hide_muted_channels = false;
            settings.flags = server_flags;
            for (channel, flags) in flags {
                let known = settings.overrides.entry(channel).or_default();
                *known = Override { flags, ..*known };
            }
            marks.notifications = Arc::new(settings);
        });
    };
    let follow = |app: &mut Application, room: &str, follow| match app
        .dispatch(Action::FollowChannel {
            room: room.into(),
            follow,
        })
        .as_slice()
    {
        [
            Effect::Backend(Command::Discord(DiscordCommand::FollowChannel { room: sent, flags })),
        ] if sent == room => Some(*flags),
        [] => None,
        other => panic!("{} effects", other.len()),
    };

    // Outside a Community server, nothing to choose.
    assert_eq!(
        app.server_notifications("discord:10").unwrap().show_all,
        None
    );
    assert!(!app.menu_choices("discord:10").contains(&ShowAllChannels));

    // A Community server shows every channel until told otherwise.
    settings(&mut app, 0, &[]);
    assert_eq!(listed(&app), ["general", "news", "memes", "Lounge"]);
    assert_eq!(
        app.server_notifications("discord:10").unwrap().show_all,
        Some(true)
    );
    let choices = app.menu_choices("discord:10");
    let at = choices.iter().position(|choice| *choice == ShowAllChannels);
    assert_eq!(at.map(|at| choices[at + 1]), Some(HideMuted));
    assert!(app.header_choices("discord:10").contains(&ShowAllChannels));
    assert_eq!(
        follow(&mut app, "discord:10:11", true),
        None,
        "not while all show"
    );
    // Turning it off with none followed follows every channel she sees.
    assert!(matches!(
        app.dispatch(Action::ShowAllChannels { server: "discord:10".into(), show: false }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowAllChannels { server, flags: 16384, follow }))]
            if server == "discord:10"
                && *follow == [("11".into(), 4096), ("12".into(), 4096), ("13".into(), 4096), ("14".into(), 4096)]
    ));

    // Following #general alone: #news goes; #memes stays, mentioning her,
    // and Lounge, a voice channel, as every voice channel does.
    settings(&mut app, 16384 | 1, &[("11", 4096)]);
    assert_eq!(
        app.server_notifications("discord:10").unwrap().show_all,
        Some(false)
    );
    assert_eq!(listed(&app), ["general", "memes", "Lounge"]);
    app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert_eq!(
        listed(&app),
        ["general", "news", "memes", "Lounge"],
        "the open one stays"
    );
    assert_eq!(
        app.menu_choices("discord:10:11"),
        [
            PinChannel,
            RemoveFromChannelList,
            CopyLink,
            ChannelMute,
            ChannelNotifications,
            EditChannel,
            CopyId
        ],
        "after pinning, before the link"
    );
    assert!(
        app.menu_choices("discord:10:12")
            .contains(&AddToChannelList)
    );
    assert_eq!(
        app.menu_choices("discord:10:4").first(),
        Some(&MarkRead),
        "#memes is unread"
    );
    assert_eq!(app.menu_choices("discord:10:4")[1], AddToChannelList);
    assert_eq!(follow(&mut app, "discord:10:12", true), Some(4096));
    assert_eq!(follow(&mut app, "discord:10:11", false), Some(0));
    assert_eq!(follow(&mut app, "discord:10:11", true), None, "followed");
    // Turning it back on keeps what she follows; off again follows nothing more.
    assert!(matches!(
        app.dispatch(Action::ShowAllChannels { server: "discord:10".into(), show: true }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowAllChannels { flags: 1, follow, .. }))]
            if follow.is_empty()
    ));
    assert!(
        app.dispatch(Action::ShowAllChannels {
            server: "discord:10".into(),
            show: false
        })
        .is_empty(),
        "already off"
    );

    // Following the category follows each channel in it; a channel's menu
    // then unfollows the category, and a pinned channel shows unfollowed.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    settings(&mut app, 16384, &[("11", 0), ("4", 4096)]);
    assert_eq!(listed(&app), ["general", "news", "memes", "Lounge"]);
    assert!(
        app.menu_choices("discord:10:12")
            .contains(&UnfollowCategory)
    );
    assert!(
        app.menu_choices("discord:10:4")
            .contains(&RemoveFromChannelList)
    );
    assert_eq!(follow(&mut app, "discord:10:4", false), Some(0));
    settings(&mut app, 16384, &[("4", 0), ("12", 2048)]);
    assert_eq!(listed(&app), ["general", "news", "memes", "Lounge"]);
    app.dispatch(Action::SelectRoom("discord:10:13".into()));
    assert_eq!(listed(&app), ["news", "memes", "Lounge"]);
    assert_eq!(
        follow(&mut app, "discord:10:12", true),
        Some(2048 | 4096),
        "keeps the pin"
    );
}

#[test]
#[cfg(feature = "discord")]
fn browse_channels_ticks_the_channels_followed_as_discords_client_does() {
    use backcord_discord::notifications::Override;
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let settings = |app: &mut Application, server_flags: u64, flags: &[(&str, u64)]| {
        let flags: Vec<(String, u64)> = flags
            .iter()
            .map(|(channel, flags)| ((*channel).to_owned(), *flags))
            .collect();
        change_server(app, |server| {
            server.community = true;
            for channel in &mut server.text_channels {
                if channel.name == "news" {
                    channel.topic = Some("All the **news** <:wave:5>".into());
                }
            }
        });
        change_marks(app, move |_, marks| {
            let mut settings =
                backcord_discord::notifications::Notifications::clone(&marks.notifications);
            settings.flags = server_flags;
            for (channel, flags) in flags {
                let known = settings.overrides.entry(channel).or_default();
                *known = Override { flags, ..*known };
            }
            marks.notifications = Arc::new(settings);
        });
    };
    fn ticked(app: &Application) -> Vec<(&str, bool, bool)> {
        app.state
            .browse
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.followed, row.by_category))
            .collect()
    }
    let tick = |app: &mut Application, room: &str, follow| {
        app.dispatch(Action::BrowseFollow {
            room: room.into(),
            follow,
        })
    };
    app.dispatch(Action::BrowseChannels);
    assert!(app.state.browse.is_none(), "not a Community server");

    // With Show All Channels on and none followed, every box is ticked.
    settings(&mut app, 0, &[]);
    app.dispatch(Action::BrowseChannels);
    assert_eq!(app.state.selected, None, "in place of the conversation");
    let browse = app.state.browse.as_ref().unwrap();
    assert_eq!(browse.server, "discord:10");
    // A topic's custom emoji come with its words, by name in them.
    let topic = browse.rows.iter().find(|row| row.name == "news").unwrap();
    assert_eq!(topic.topic, "All the news :wave:");
    assert_eq!(topic.topic_emoji.len(), 1);
    assert_eq!(topic.topic_emoji[0].id, "5");
    let kinds: Vec<_> = browse
        .rows
        .iter()
        .map(|row| (row.id.as_str(), row.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("discord:10:4", BrowsedKind::Category),
            ("discord:10:11", BrowsedKind::Text),
            ("discord:10:12", BrowsedKind::Text),
            ("discord:10:13", BrowsedKind::Text),
            ("discord:10:14", BrowsedKind::Voice),
        ]
    );
    assert!(ticked(&app).iter().all(|(_, followed, _)| *followed));
    // Clearing one follows the rest and lists only those.
    assert!(matches!(
        tick(&mut app, "discord:10:12", false).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowAllChannels { server, flags: 16384, follow }))]
            if server == "discord:10"
                && *follow == [("11".into(), 4096), ("13".into(), 4096), ("14".into(), 4096)]
    ));
    assert!(
        tick(&mut app, "discord:10:11", true).is_empty(),
        "already ticked"
    );

    // Discord's word shows; ticking a channel or the category follows it.
    settings(&mut app, 16384, &[("11", 4096), ("13", 4096), ("14", 4096)]);
    assert_eq!(
        ticked(&app),
        [
            ("Talk", false, false),
            ("general", true, false),
            ("news", false, false),
            ("memes", true, false),
            ("Lounge", true, false),
        ]
    );
    assert!(matches!(
        tick(&mut app, "discord:10:4", true).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::FollowChannel { room, flags: 4096 }))]
            if room == "discord:10:4"
    ));
    // A followed category's channels change only with it.
    settings(&mut app, 16384, &[("4", 4096)]);
    assert_eq!(ticked(&app)[2], ("news", true, true));
    assert!(tick(&mut app, "discord:10:12", false).is_empty());

    // With Show All Channels on and some followed, ticking one turns it off.
    settings(&mut app, 0, &[("4", 0), ("11", 4096), ("13", 0), ("14", 0)]);
    assert!(matches!(
        tick(&mut app, "discord:10:12", true).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowAllChannels { flags: 16384, follow, .. }))]
            if *follow == [("12".into(), 4096)]
    ));

    // A conversation, or another place, takes its place.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(app.state.browse.is_none());
    app.dispatch(Action::BrowseChannels);
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    assert!(app.state.browse.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn discord_channels_and_categories_are_made_changed_and_deleted_from_their_menus() {
    use MenuChoice::*;
    use backcord_discord::ready::permission;
    use chat::{ChannelKind, ChannelSettings};
    let mut app = discord_server();
    assert!(
        !app.menu_choices("discord:10").contains(&CreateChannel),
        "nobody may manage channels"
    );
    assert!(
        app.dispatch(Action::NewChannel {
            place: "discord:10".into(),
            kind: ChannelKind::Text
        })
        .is_empty()
    );
    assert!(app.state.channel_dialog.is_none());
    assert!(
        !app.may_create_channel("discord:10:4"),
        "the \"+\" on a category heading needs Manage Channels"
    );
    change_server(&mut app, |server| {
        let bits =
            permission::VIEW_CHANNEL | permission::SEND_MESSAGES | permission::MANAGE_CHANNELS;
        server.put_role(
            &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(app.may_create_channel("discord:10:4"));
    assert!(
        !app.may_create_channel("discord:10:11"),
        "a channel is no category"
    );
    assert!(!app.may_create_channel(""));
    assert_eq!(
        app.menu_choices("discord:10")[7..],
        [CreateChannel, CreateCategory, LeaveServer, CopyLink, CopyId]
    );
    assert_eq!(
        app.header_choices("discord:10"),
        [
            ServerSettings,
            CreateChannel,
            CreateCategory,
            ServerNotifications,
            PrivacySettings,
            EditServerProfile,
            HideMuted,
            LeaveServer,
            CopyId
        ]
    );
    assert_eq!(
        app.menu_choices("discord:10:11"),
        [
            PinChannel,
            CopyLink,
            ChannelMute,
            ChannelNotifications,
            EditChannel,
            DuplicateChannel,
            CreateChannel,
            DeleteChannel,
            CopyId
        ]
    );
    assert_eq!(
        app.menu_choices("discord:10:4"),
        [
            MarkRead,
            CollapseAllCategories,
            ChannelMute,
            ChannelNotifications,
            EditChannel,
            DeleteChannel,
            CopyId
        ]
    );

    // From the server: text or voice, outside any category.
    app.dispatch(Action::NewChannel {
        place: "discord:10".into(),
        kind: ChannelKind::Text,
    });
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert_eq!(dialog.ask, ChannelAsk::Create { parent: None });
    assert_eq!(
        (dialog.server.as_str(), dialog.server_name.as_str()),
        ("discord:10", "Test")
    );
    let named = |name: &str| ChannelSettings {
        name: name.into(),
        ..Default::default()
    };
    assert!(
        app.dispatch(Action::SaveChannel {
            kind: ChannelKind::Text,
            settings: named("  ")
        })
        .is_empty()
    );
    assert_eq!(
        app.state.channel_dialog.as_ref().unwrap().error.as_deref(),
        Some("Give it a name.")
    );
    assert!(matches!(
        app.dispatch(Action::SaveChannel { kind: ChannelKind::Text, settings: named(" Plans  For Later ") }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateChannel {
            server, kind: ChannelKind::Text, parent: None, copy_of: None, settings, overwrites
        }))] if server == "discord:10" && settings.name == "plans-for-later" && overwrites.is_empty()
    ));
    assert!(
        app.dispatch(Action::SaveChannel {
            kind: ChannelKind::Text,
            settings: named("again")
        })
        .is_empty(),
        "one save at a time"
    );
    app.apply(Event::ChannelSaved(Err(
        "Couldn't make the channel: no".into()
    )));
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert!(!dialog.saving);
    assert_eq!(
        dialog.error.as_deref(),
        Some("Couldn't make the channel: no")
    );
    assert!(matches!(
        app.dispatch(Action::SaveChannel { kind: ChannelKind::Voice, settings: named("Hang Out") }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateChannel {
            kind: ChannelKind::Voice, settings, ..
        }))] if settings.name == "Hang Out"
    ));
    app.apply(Event::ChannelSaved(Ok(Some("discord:10:15".into()))));
    assert!(app.state.channel_dialog.is_none());

    // From a channel: one like it, in its category.
    app.dispatch(Action::NewChannel {
        place: "discord:10:14".into(),
        kind: ChannelKind::Text,
    });
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert_eq!(
        dialog.ask,
        ChannelAsk::Create {
            parent: Some("discord:10:4".into())
        }
    );
    assert_eq!(
        (dialog.name.as_str(), dialog.kind),
        ("Talk", ChannelKind::Voice)
    );
    app.dispatch(Action::CloseChannelDialog);

    app.dispatch(Action::NewChannel {
        place: "discord:10".into(),
        kind: ChannelKind::Category,
    });
    assert!(
        matches!(
            app.dispatch(Action::SaveChannel { kind: ChannelKind::Voice, settings: named("Games Night") }).as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::CreateChannel {
                kind: ChannelKind::Category, settings, ..
            }))] if settings.name == "Games Night"
        ),
        "a category stays one, and keeps its capitals"
    );
    app.dispatch(Action::CloseChannelDialog);
    assert!(
        app.state.channel_dialog.is_some(),
        "it stays until Discord answers"
    );
    app.apply(Event::ChannelSaved(Err("no".into())));
    app.dispatch(Action::CloseChannelDialog);
    assert!(app.state.channel_dialog.is_none());

    // A text channel's settings open over the window, loading Overview
    // first.
    let general = "discord:10:11".to_owned();
    assert!(matches!(
        app.dispatch(Action::OpenChannelSettings(general.clone())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ChannelSettings { room }))] if *room == general
    ));
    let input = |app: &mut Application, input| app.dispatch(Action::ChannelSettings(input));
    assert!(
        input(&mut app, ChannelInput::Save).is_empty(),
        "not before they're here"
    );
    let loaded = ChannelSettings {
        name: "general".into(),
        topic: "Say hi".into(),
        slowmode: 10,
        nsfw: false,
        announcement: Some(false),
        archive_after: 0,
        flags: 2,
        ..Default::default()
    };
    app.apply(Event::ChannelLoaded {
        room: "discord:10:12".into(),
        result: Ok(ChannelSettings::default()),
    });
    let screen = |app: &Application| app.state.channel_settings.clone().unwrap();
    assert!(screen(&app).overview.is_none(), "another channel's");
    app.apply(Event::ChannelLoaded {
        room: general.clone(),
        result: Ok(loaded.clone()),
    });
    assert_eq!(screen(&app).overview.unwrap().1, loaded);
    input(&mut app, ChannelInput::Slowmode(7));
    assert!(!screen(&app).changed(), "only Discord's slowmodes");
    input(&mut app, ChannelInput::Slowmode(30));
    input(&mut app, ChannelInput::ArchiveAfter(99));
    assert_eq!(
        screen(&app).overview.unwrap().1.archive_after,
        0,
        "only Discord's Hide After Inactivity"
    );
    input(&mut app, ChannelInput::ArchiveAfter(60));
    // Content Visibility is one of three, and keeps the other flags.
    let visibility = |spoiler, nsfw| ChannelInput::Visibility { spoiler, nsfw };
    input(&mut app, visibility(true, false));
    let draft = screen(&app).overview.unwrap().1;
    assert_eq!((draft.flags, draft.nsfw), (SPOILER_CHANNEL | 2, false));
    input(&mut app, visibility(false, true));
    let draft = screen(&app).overview.unwrap().1;
    assert_eq!((draft.flags, draft.nsfw), (2, true));
    input(&mut app, visibility(false, false));
    input(&mut app, ChannelInput::Name("General Chat".into()));
    assert!(screen(&app).changed());
    assert!(
        input(&mut app, ChannelInput::Close).is_empty() && screen(&app).nudge == 1,
        "closing waits for the bar"
    );
    assert!(matches!(
        input(&mut app, ChannelInput::Save).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::EditChannel {
            room, kind: ChannelKind::Text, settings, was
        }))] if *room == general && was.name == "general" && settings.slowmode == 30 && settings.topic == "Say hi"
            && settings.name == "general-chat"
            && settings.archive_after == 60
    ));
    app.apply(Event::ChannelSaved(Ok(None)));
    assert!(!screen(&app).saving && !screen(&app).changed());
    input(&mut app, ChannelInput::Close);
    assert!(app.state.channel_settings.is_none());

    // A voice channel and a category have only their names.
    assert!(
        app.dispatch(Action::OpenChannelSettings("discord:10:4".into()))
            .is_empty()
    );
    assert_eq!(screen(&app).kind, ChannelKind::Category);
    assert_eq!(screen(&app).overview.unwrap().0.name, "Talk");
    input(&mut app, ChannelInput::Close);

    app.dispatch(Action::AskChannel(ChannelAsk::Duplicate(general.clone())));
    assert_eq!(
        app.state
            .channel_dialog
            .as_ref()
            .unwrap()
            .settings
            .as_ref()
            .unwrap()
            .name,
        "general"
    );
    assert!(matches!(
        app.dispatch(Action::SaveChannel { kind: ChannelKind::Text, settings: named("general") }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateChannel {
            copy_of: Some(copy), kind: ChannelKind::Text, ..
        }))] if *copy == general
    ));
    app.apply(Event::ChannelSaved(Ok(None)));

    app.dispatch(Action::AskChannel(ChannelAsk::Delete(
        "discord:10:4".into(),
    )));
    assert!(matches!(
        app.dispatch(Action::SaveChannel { kind: ChannelKind::Text, settings: ChannelSettings::default() }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DeleteChannel { room }))] if room == "discord:10:4"
    ));
    app.apply(Event::ChannelSaved(Ok(None)));
    assert!(app.state.channel_dialog.is_none());

    // Discord takes no changes while it's away.
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Connecting,
        ..backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap())
    }));
    assert!(!app.menu_choices("discord:10:11").contains(&EditChannel));
}

/// A private channel's dialog goes on to who sees it, and makes it with
/// everyone kept out but those and this account; announcement channels and
/// stages only go to Community servers.
#[test]
#[cfg(feature = "discord")]
fn a_private_channel_is_made_for_the_roles_and_members_picked() {
    use backcord_discord::ready::permission;
    use chat::{ChannelKind, ChannelOverwrite, ChannelSettings, RoleAction, RoleMember};
    let mut app = discord_server();
    let everyone = |app: &mut Application, bits: u64| {
        change_server(app, |server| {
            server.put_role(
                &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                    "permissions": bits.to_string()}),
            );
        });
    };
    everyone(
        &mut app,
        permission::VIEW_CHANNEL | permission::MANAGE_CHANNELS,
    );
    let open = |app: &mut Application, kind| {
        app.dispatch(Action::NewChannel {
            place: "discord:10".into(),
            kind,
        });
    };
    let save = |app: &mut Application, kind, name: &str| {
        app.dispatch(Action::SaveChannel {
            kind,
            settings: ChannelSettings {
                name: name.into(),
                ..Default::default()
            },
        })
    };
    let made = |effects: Vec<Effect>| match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::CreateChannel {
                kind,
                settings,
                overwrites,
                ..
            })),
        ] => (*kind, settings.name.clone(), overwrites.clone()),
        other => panic!("{} effects", other.len()),
    };
    let access = |app: &mut Application, input| app.dispatch(Action::ChannelAccess(input));
    let overwrite = |id: &str, member, allow, deny| ChannelOverwrite {
        id: id.into(),
        member,
        allow,
        deny,
    };
    let ann = RoleMember {
        id: "2".into(),
        name: "Ann".into(),
        ..Default::default()
    };

    open(&mut app, ChannelKind::Text);
    access(&mut app, AccessInput::Private(true));
    assert!(save(&mut app, ChannelKind::Voice, " ").is_empty());
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert!(
        dialog.error.is_some() && !dialog.access.picking,
        "a name first"
    );
    assert!(save(&mut app, ChannelKind::Voice, "Back Room").is_empty());
    let dialog = app.state.channel_dialog.clone().unwrap();
    assert!(dialog.access.picking && !dialog.saving && dialog.error.is_none());
    assert!(matches!(
        access(&mut app, AccessInput::Find("an".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::RoleAction {
            server, action: RoleAction::FindMembers(query)
        }))] if server == "discord:10" && query == "an"
    ));
    for (query, found) in [("a", 0), ("an", 1)] {
        app.apply(Event::RoleCandidates {
            server: "discord:10".into(),
            query: query.into(),
            members: vec![ann.clone()],
        });
        let dialog = app.state.channel_dialog.as_ref().unwrap();
        assert_eq!(dialog.access.found.len(), found, "{query}");
    }
    access(&mut app, AccessInput::Role("20".into()));
    access(&mut app, AccessInput::Role("30".into()));
    access(&mut app, AccessInput::Role("20".into()));
    access(&mut app, AccessInput::Member(ann));
    let reach = permission::VIEW_CHANNEL | permission::CONNECT;
    assert_eq!(
        made(save(&mut app, ChannelKind::Voice, "Back Room")),
        (
            ChannelKind::Voice,
            "Back Room".to_owned(),
            vec![
                overwrite("10", false, 0, reach),
                overwrite("1", true, reach, 0),
                overwrite("30", false, reach, 0),
                overwrite("2", true, reach, 0),
            ]
        )
    );
    app.apply(Event::ChannelSaved(Ok(None)));

    // A category is only seen, and an administrator needs no overwrite.
    everyone(&mut app, permission::ADMINISTRATOR);
    open(&mut app, ChannelKind::Category);
    access(&mut app, AccessInput::Private(true));
    assert!(save(&mut app, ChannelKind::Category, "Staff").is_empty());
    assert_eq!(
        made(save(&mut app, ChannelKind::Category, "Staff")).2,
        [overwrite("10", false, 0, permission::VIEW_CHANNEL)]
    );
    app.apply(Event::ChannelSaved(Ok(None)));

    open(&mut app, ChannelKind::Text);
    assert_eq!(
        made(save(&mut app, ChannelKind::Forum, "Big Ideas")),
        (ChannelKind::Forum, "big-ideas".to_owned(), vec![])
    );
    app.apply(Event::ChannelSaved(Ok(None)));
    open(&mut app, ChannelKind::Text);
    assert!(save(&mut app, ChannelKind::Stage, "Talks").is_empty());
    assert_eq!(
        app.state.channel_dialog.as_ref().unwrap().error.as_deref(),
        Some("Only Community servers have channels of this type.")
    );
    change_server(&mut app, |server| server.community = true);
    assert_eq!(
        made(save(&mut app, ChannelKind::Stage, "Talks")).0,
        ChannelKind::Stage
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_voice_channel_made_or_deleted_shows_or_goes_with_the_next_snapshot() {
    use backcord_discord::service::VoiceMember;
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let listed = |app: &Application| -> Vec<(String, Vec<String>, Option<String>)> {
        app.state
            .scoped_rooms()
            .filter(|room| room.voice)
            .map(|room| {
                (
                    room.name.clone(),
                    room.people.iter().map(|person| person.id.clone()).collect(),
                    room.voice_status.as_deref().map(str::to_owned),
                )
            })
            .collect()
    };
    assert_eq!(listed(&app), [("Lounge".into(), vec![], None)]);
    let changes = app.state.list_changes;
    // A bot makes a room as Dave joins, moves him there and gives it a
    // status: the snapshot that has it lists it, with him and its status.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let server = &mut snapshot.servers[0];
    Arc::make_mut(&mut server.server).put_channel(&serde_json::json!({
        "id": "15", "type": 2, "name": "Dave's Channel", "position": 4, "parent_id": "4",
    }));
    let channels = server.channels().map(|_| ChannelMarks::default()).collect();
    Arc::make_mut(&mut server.marks).channels = channels;
    snapshot.voice.insert(
        "15".into(),
        vec![VoiceMember {
            user_id: "4".into(),
            name: "Dave".into(),
            avatar: String::new(),
            decoration: None,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            streaming: false,
            video: false,
            suppressed: false,
            requested_to_speak: None,
            elsewhere: false,
            session: None,
            tag: None,
            style: None,
            color: None,
        }],
    );
    Arc::make_mut(&mut snapshot.voice_status).insert("15".into(), Arc::from("Chilling"));
    app.apply(discord_event(snapshot.clone()));
    assert_eq!(
        listed(&app),
        [
            ("Lounge".into(), vec![], None),
            (
                "Dave's Channel".into(),
                vec!["4".into()],
                Some("Chilling".into())
            ),
        ]
    );
    assert_ne!(app.state.list_changes, changes, "the lists are made again");
    // Deleted, it goes with the next.
    let changes = app.state.list_changes;
    let server = &mut snapshot.servers[0];
    Arc::make_mut(&mut server.server).remove_channel("15");
    let channels = server.channels().map(|_| ChannelMarks::default()).collect();
    Arc::make_mut(&mut server.marks).channels = channels;
    snapshot.voice.remove("15");
    Arc::make_mut(&mut snapshot.voice_status).remove("15");
    app.apply(discord_event(snapshot));
    assert_eq!(listed(&app), [("Lounge".into(), vec![], None)]);
    assert_ne!(app.state.list_changes, changes);
}

/// A voice channel's status may be set where Discord lets it: with Set
/// Voice Channel Status, which administrators and the owner hold, from
/// inside the channel. The list offers it under the channel this account is
/// in, and its dialog starts with the status there and sends what's written.
#[test]
#[cfg(feature = "discord")]
fn a_voice_channels_status_is_offered_only_where_it_may_be_set() {
    use crate::chat::{ChannelKind, ChannelSettings};
    use backcord_discord::ready::{Server, permission};
    const LOUNGE: &str = "discord:10:14";
    let everyone = |extra: u64| {
        move |server: &mut Server| {
            server.put_role(&serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                "permissions": (permission::VIEW_CHANNEL | permission::SEND_MESSAGES | extra).to_string()}));
        }
    };
    let offered = |app: &Application| {
        (
            app.voice_status_offered().map(str::to_owned),
            app.menu_choices(LOUNGE)
                .contains(&MenuChoice::SetChannelStatus),
        )
    };
    let mut app = discord_server();
    change_server(&mut app, everyone(permission::SET_VOICE_CHANNEL_STATUS));
    assert_eq!(
        offered(&app),
        (None, false),
        "out of its call, it takes Manage Channels too"
    );
    app.state.voice.room = Some(LOUNGE.into());
    app.state.voice.phase = voice::Phase::Connected;
    assert_eq!(offered(&app), (Some(LOUNGE.into()), true));
    // Without the permission, neither the line nor the menu, nor the dialog.
    change_server(&mut app, everyone(0));
    assert_eq!(offered(&app), (None, false));
    app.dispatch(Action::AskChannel(ChannelAsk::Status(LOUNGE.into())));
    assert!(app.state.channel_dialog.is_none());
    change_server(&mut app, everyone(permission::ADMINISTRATOR));
    assert_eq!(
        offered(&app),
        (Some(LOUNGE.into()), true),
        "an administrator"
    );
    change_server(&mut app, |server| {
        everyone(0)(server);
        server.owner_id = Some("1".into());
    });
    assert_eq!(offered(&app), (Some(LOUNGE.into()), true), "the owner");

    // The dialog starts with the status the channel has.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    Arc::make_mut(&mut snapshot.voice_status).insert("14".into(), Arc::from("Chilling"));
    app.apply(discord_event(snapshot));
    app.dispatch(Action::AskChannel(ChannelAsk::Status(LOUNGE.into())));
    let dialog = app.state.channel_dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.settings.as_ref().unwrap().name, "Chilling");
    let settings = ChannelSettings {
        name: "Games night".into(),
        ..Default::default()
    };
    assert!(matches!(
        app.dispatch(Action::SaveChannel { kind: ChannelKind::Voice, settings }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetVoiceStatus { room, status }))]
            if room == LOUNGE && status == "Games night"
    ));
}

/// A big server's member list goes on as it's scrolled: its rows are asked
/// of Discord, only for a server's channel and while connected.
#[test]
#[cfg(feature = "discord")]
fn a_scrolled_member_list_asks_for_the_rows_in_view() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    app.state.discord_online = true;
    let effects = app.dispatch(Action::ScrollMembers(275));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::ScrollMembers { room, first: 275 }))
                if room == "discord:10:11"
        )),
        "the rows about the one in view"
    );
    let asks = |effects: Vec<Effect>| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::ScrollMembers { .. }))
            )
        })
    };
    app.state.discord_online = false;
    assert!(!asks(app.dispatch(Action::ScrollMembers(275))), "offline");
}

#[test]
#[cfg(feature = "discord")]
fn a_voice_channel_shown_tells_discord_its_server_is_on_screen() {
    // A server shown only with a voice channel's call hears of its voice
    // channels live, as Discord's client subscribes to the server of each
    // channel selected: one a bot makes or deletes shows at once.
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    // Joining its call, from its row or elsewhere, hears of its server's
    // calls live, leaving what's on screen as it is.
    app.state.discord_online = true;
    let effects = app.dispatch(Action::SelectRoom("discord:10:14".into()));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::PeekServer { server }))
                if server == "discord:10"
        )),
        "joining a voice channel's call"
    );
    // Its call shown, without joining it.
    let effects = app.dispatch(Action::Open("discord:10:14".into()));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::ViewServer { room }))
                if room == "discord:10:14"
        )),
        "the server of a voice channel shown is on screen"
    );
    // A text channel opens, which tells Discord already.
    let effects = app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::ViewServer { .. }))
    )));
}

/// Only servers this account is in are asked for: a DM's chat window has none.
#[test]
#[cfg(feature = "discord")]
fn the_chat_windows_servers_are_heard_live() {
    let mut app = discord_server();
    let servers = ["discord:10", "discord:77", "discord:@me"].map(str::to_owned);
    let effects = app.dispatch(Action::HearServers(servers.to_vec()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::HearServers { servers }))]
            if *servers == ["discord:10"]
    ));
}

/// A private channel made in a private category starts with the roles that
/// see the category; one made in a category everyone sees, with none.
#[test]
#[cfg(feature = "discord")]
fn a_private_channel_starts_with_its_private_categorys_roles() {
    use crate::chat::ChannelKind;
    use backcord_discord::{
        ready,
        service::{Snapshot, Status},
    };
    let mut app = Application::default();
    let server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "1", "properties": {"name": "Test"},
        "roles": [
            {"id": "10", "name": "@everyone", "position": 0, "permissions": "1024"},
            {"id": "20", "name": "Mods", "position": 1, "permissions": "0"},
            {"id": "21", "name": "Bots", "position": 2, "permissions": "0"},
        ],
        "channels": [
            {"id": "4", "type": 4, "name": "Staff", "position": 0, "permission_overwrites": [
                {"id": "10", "type": 0, "allow": "0", "deny": "1024"},
                {"id": "20", "type": 0, "allow": "1024", "deny": "0"},
                {"id": "21", "type": 0, "allow": "0", "deny": "2048"},
            ]},
            {"id": "5", "type": 4, "name": "Open", "position": 1},
            {"id": "11", "type": 0, "name": "plans", "position": 0, "parent_id": "4"},
            {"id": "12", "type": 0, "name": "general", "position": 0, "parent_id": "5"},
        ],
    }))
    .unwrap();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::from(server)],
        ..Default::default()
    }));
    assert_eq!(
        app.private_category("discord:10:4"),
        Some(vec!["20".to_owned()])
    );
    assert_eq!(app.private_category("discord:10:5"), None);
    let mut roles = |place: &str| {
        app.dispatch(Action::NewChannel {
            place: place.into(),
            kind: ChannelKind::Text,
        });
        app.dispatch(Action::ChannelAccess(AccessInput::Private(true)));
        let dialog = app.state.channel_dialog.clone().expect("open");
        app.dispatch(Action::CloseChannelDialog);
        dialog.access.roles
    };
    assert_eq!(roles("discord:10:11"), ["20"]);
    assert!(roles("discord:10:12").is_empty());
}

/// Gives @everyone in the test server just these rights.
#[cfg(feature = "discord")]
fn everyone_may(bits: u64) -> impl FnOnce(&mut backcord_discord::ready::Server) {
    move |server| {
        server.put_role(&serde_json::json!({
            "id": "10", "name": "@everyone", "position": 0, "permissions": bits.to_string()
        }));
    }
}

/// Each letter typed of Auto Voice Status let it set the channel's again,
/// past the five a minute it keeps to.
#[test]
#[cfg(feature = "discord")]
fn auto_voice_status_keeps_to_its_limit_while_its_text_changes() {
    use backcord_discord::ready::permission;
    let mut app = discord_server();
    change_server(
        &mut app,
        everyone_may(permission::VIEW_CHANNEL | permission::SET_VOICE_CHANNEL_STATUS),
    );
    app.state.voice.room = Some("discord:10:14".into());
    app.state.voice.phase = voice::Phase::Connected;
    let sets = (1..=12)
        .flat_map(|length| {
            app.dispatch(Action::AutoVoiceStatus(Some(
                crate::application::AutoVoiceStatus {
                    status: String::new(),
                    plain: "Hello, world"[..length].into(),
                    learn: false,
                    excluded: vec![],
                },
            )))
        })
        .filter(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::SetVoiceStatus { .. }))
            )
        })
        .count();
    assert_eq!(sets, 5);
}

/// Showing the hidden channels told of each as a new one.
#[test]
#[cfg(feature = "discord")]
fn hidden_channels_shown_are_not_new_ones() {
    crate::extras::set_new_channel_alerts(true);
    let mut app = discord_server();
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let marks = Arc::make_mut(&mut snapshot.servers[0].marks);
    marks.channels[1].access = backcord_discord::ready::Access::Hidden;
    app.apply(discord_event(snapshot));
    let hidden = app.dispatch(Action::ShowHiddenChannels(true));
    let listed = app.discord_index.rooms().count();
    let back = app.dispatch(Action::ShowHiddenChannels(false));
    assert!(
        app.discord_index.rooms().count() < listed,
        "some are hidden"
    );
    let again = app.dispatch(Action::ShowHiddenChannels(true));
    crate::extras::set_new_channel_alerts(false);
    for effects in [hidden, back, again] {
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, Effect::Notify(_)))
        );
    }
}
