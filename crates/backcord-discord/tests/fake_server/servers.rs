//! Servers: channels, notifications, settings, roles, moderation and members.

use backcord_discord::server_settings::CommandOverwrite;

use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_notification_settings() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("changes_notification_settings").await;
    // The server's and #general's notification settings, as Discord
    // confirms them: a channel's mute keeps its level, and the server's
    // switches are its own.
    let ours = |snapshot: &Snapshot| {
        snapshot
            .servers
            .iter()
            .find(|server| server.id == guild)
            .cloned()
            .unwrap()
    };
    let change = |channel: Option<&'static str>, change| {
        let (discord, guild, general) = (discord.clone(), guild.clone(), general.clone());
        async move {
            let channel = channel.map(|_| general.as_str());
            discord
                .change_notifications(&guild, channel, change)
                .await
                .unwrap();
        }
    };
    let here = Some("general");
    change(
        here,
        Change::Mute {
            muted: true,
            seconds: Some(3600),
        },
    )
    .await;
    change(here, Change::Level(Some(Level::Nothing))).await;
    change(None, Change::HideMutedChannels(true)).await;
    change(None, Change::Level(Some(Level::All))).await;
    let muted = snapshot_where(&discord, |snapshot| {
        let server = ours(snapshot);
        server.marks.notifications.hide_muted_channels
            && server.marks.notifications.level == Some(Level::All)
            && server.text_channels().next().unwrap().marks.muted
            && server.marks.notifications.of(&general).level == Some(Level::Nothing)
    })
    .await;
    let own = ours(&muted).marks.notifications.of(&general);
    assert!(own.mute.muted && own.mute.until.is_some());
    change(
        here,
        Change::Mute {
            muted: false,
            seconds: None,
        },
    )
    .await;
    change(
        None,
        Change::Mute {
            muted: true,
            seconds: None,
        },
    )
    .await;
    snapshot_where(&discord, |snapshot| {
        let server = ours(snapshot);
        server.marks.muted
            && server.marks.notifications.mute.until.is_none()
            && !server.text_channels().next().unwrap().marks.muted
            && server.marks.notifications.of(&general).level == Some(Level::Nothing)
    })
    .await;
    // As it was, for what follows.
    change(
        None,
        Change::Mute {
            muted: false,
            seconds: None,
        },
    )
    .await;
    change(None, Change::HideMutedChannels(false)).await;
    change(None, Change::Level(Some(Level::Mentions))).await;
    change(here, Change::Level(None)).await;
    // "@mentions + Unreads" and the server's other switches, as Discord's
    // Notification Settings writes them, and an override taken off.
    let flags = ours(&discord.snapshots().borrow())
        .marks
        .notifications
        .preset_flags(true);
    change(
        None,
        Change::Preset {
            level: Some(Level::Mentions),
            flags,
        },
    )
    .await;
    change(None, Change::SuppressHighlights(true)).await;
    change(None, Change::MuteEvents(true)).await;
    change(None, Change::MobilePush(false)).await;
    change(here, Change::Level(Some(Level::Nothing))).await;
    let set = snapshot_where(&discord, |snapshot| {
        let settings = &ours(snapshot).marks.notifications;
        settings.hybrid()
            && settings.suppress_highlights
            && settings.mute_events
            && !settings.mobile_push
            && settings.of(&general).level == Some(Level::Nothing)
    })
    .await;
    let settings = &ours(&set).marks.notifications;
    let overridden: Vec<&str> = settings.overridden().map(|(id, _)| id).collect();
    assert_eq!(overridden, [general.as_str()]);
    change(
        here,
        Change::Clear {
            flags: settings.of(&general).flags,
        },
    )
    .await;
    let flags = settings.preset_flags(false);
    change(
        None,
        Change::Preset {
            level: Some(Level::Mentions),
            flags,
        },
    )
    .await;
    change(None, Change::SuppressHighlights(false)).await;
    change(None, Change::MuteEvents(false)).await;
    change(None, Change::MobilePush(true)).await;
    snapshot_where(&discord, |snapshot| {
        let settings = &ours(snapshot).marks.notifications;
        !settings.hybrid()
            && settings.level == Some(Level::Mentions)
            && !settings.suppress_highlights
            && settings.mobile_push
            && settings.overridden().next().is_none()
    })
    .await;
    snapshot_where(&discord, |snapshot| {
        let server = ours(snapshot);
        !server.marks.muted
            && server.marks.notifications.level == Some(Level::Mentions)
            && server.marks.notifications.of(&general).level.is_none()
    })
    .await;

    // Pinning #general to the top sets its override's flags, through the
    // settings of several servers at once, and keeps its level; unpinning
    // leaves the opt-in flag that pinning set.
    change(here, Change::Level(Some(Level::All))).await;
    let flags = ours(&discord.snapshots().borrow())
        .marks
        .notifications
        .of(&general)
        .pin_flags(true);
    assert_eq!(flags, 6144);
    discord
        .channel_flags(&guild, &general, flags)
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        let own = ours(snapshot).marks.notifications.of(&general);
        own.pinned() && own.level == Some(Level::All)
    })
    .await;
    discord.channel_flags(&guild, &general, 4096).await.unwrap();
    change(here, Change::Level(None)).await;
    let unpinned = snapshot_where(&discord, |snapshot| {
        let own = ours(snapshot).marks.notifications.of(&general);
        !own.pinned() && own.level.is_none()
    })
    .await;
    assert_eq!(ours(&unpinned).marks.notifications.of(&general).flags, 4096);

    // A Community server lists only the channels followed once Show All
    // Channels is off, which the server's own flags say, following channels
    // with it; a channel's flags take it off the list.
    post_control(server, "/_control/guild", r#"{"features": ["COMMUNITY"]}"#);
    snapshot_where(&discord, |snapshot| ours(snapshot).community).await;
    discord
        .show_all_channels(&guild, 16384, &[(general.clone(), 4096)])
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        let server = ours(snapshot);
        server.follows_only() && server.marks.notifications.follows(&general, None)
    })
    .await;
    discord.channel_flags(&guild, &general, 0).await.unwrap();
    discord.show_all_channels(&guild, 0, &[]).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        let server = ours(snapshot);
        !server.follows_only() && !server.marks.notifications.follows(&general, None)
    })
    .await;
    post_control(server, "/_control/guild", r#"{"features": []}"#);
    snapshot_where(&discord, |snapshot| !ours(snapshot).community).await;

    // A category mutes as a channel does, and its channels show muted.
    let category = ours(&discord.snapshots().borrow())
        .text_channels
        .iter()
        .find(|channel| channel.id == general)
        .and_then(|channel| channel.parent.clone())
        .unwrap();
    let mute_category = |muted: bool| {
        let (discord, guild, category) = (discord.clone(), guild.clone(), category.clone());
        async move {
            let seconds = muted.then_some(900);
            discord
                .change_notifications(&guild, Some(&category), Change::Mute { muted, seconds })
                .await
                .unwrap();
        }
    };
    let general_muted = |snapshot: &Snapshot| {
        ours(snapshot)
            .text_channels()
            .any(|channel| channel.id == general && channel.marks.muted)
    };
    mute_category(true).await;
    snapshot_where(&discord, |snapshot| {
        general_muted(snapshot) && ours(snapshot).marks.notifications.of(&category).mute.muted
    })
    .await;
    mute_category(false).await;
    snapshot_where(&discord, |snapshot| !general_muted(snapshot)).await;
}

/// New Server Settings: a server joined gets those chosen, set with its
/// GUILD_CREATE; one READY already lists keeps its own.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sets_new_server_settings_in_a_server_joined() {
    use backcord_discord::service::{NewServerSettings, set_new_server_settings};
    /// Nothing chosen again however the test ends.
    struct Chosen;
    impl Drop for Chosen {
        fn drop(&mut self) {
            set_new_server_settings(NewServerSettings::default());
        }
    }
    let _chosen = Chosen;
    set_new_server_settings(NewServerSettings {
        mute: true,
        suppress_everyone: true,
        suppress_roles: true,
        mute_events: true,
        no_mobile_push: true,
    });
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        ..
    } = Fixture::start("sets_new_server_settings_in_a_server_joined").await;
    let ours = |snapshot: &Snapshot| {
        snapshot
            .servers
            .iter()
            .find(|known| known.id == guild)
            .map(|known| known.marks.clone())
    };
    // READY's server, as it was; a change Discord confirms comes after
    // anything sent on connecting.
    discord
        .change_notifications(&guild, None, Change::HideMutedChannels(true))
        .await
        .unwrap();
    let ready = snapshot_where(&discord, |snapshot| {
        ours(snapshot).is_some_and(|marks| marks.notifications.hide_muted_channels)
    })
    .await;
    let marks = ours(&ready).unwrap();
    assert!(!marks.muted && !marks.notifications.suppress_everyone);
    assert!(marks.notifications.mobile_push);
    discord
        .change_notifications(&guild, None, Change::HideMutedChannels(false))
        .await
        .unwrap();
    // Left and joined again: each switch chosen is set.
    discord.leave_server(&guild).await.unwrap();
    snapshot_where(&discord, |snapshot| ours(snapshot).is_none()).await;
    post_control(server, "/_control/rejoin", "");
    let joined = snapshot_where(&discord, |snapshot| {
        ours(snapshot).is_some_and(|marks| marks.muted && !marks.notifications.mobile_push)
    })
    .await;
    let settings = ours(&joined).unwrap().notifications.clone();
    assert!(settings.mute.muted && settings.mute.until.is_none());
    assert!(settings.suppress_everyone && settings.suppress_roles && settings.mute_events);
    assert!(!settings.hide_muted_channels, "the rest as it was");
    // As it was, for what follows.
    for change in [
        Change::Mute {
            muted: false,
            seconds: None,
        },
        Change::SuppressEveryone(false),
        Change::SuppressRoles(false),
        Change::MuteEvents(false),
        Change::MobilePush(true),
    ] {
        discord
            .change_notifications(&guild, None, change)
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn follows_the_topic() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        bob,
        ..
    } = Fixture::start("follows_the_topic").await;
    let ours = |snapshot: &Snapshot| {
        snapshot
            .servers
            .iter()
            .find(|server| server.id == guild)
            .cloned()
            .unwrap()
    };
    // #general's topic comes with the server, and CHANNEL_UPDATE changes it.
    let topic = |snapshot: &Snapshot| {
        ours(snapshot)
            .text_channels
            .iter()
            .find(|channel| channel.id == general)
            .and_then(|channel| channel.topic.clone())
    };
    let first = topic(&discord.snapshots().borrow()).unwrap();
    assert!(first.contains(&format!("<@{bob}>")), "{first}");
    post_control(server, "/_control/topic", "New **plans**");
    snapshot_where(&discord, |snapshot| {
        topic(snapshot).as_deref() == Some("New **plans**")
    })
    .await;
    post_control(server, "/_control/topic", "");
    snapshot_where(&discord, |snapshot| topic(snapshot).is_none()).await;
    post_control(server, "/_control/topic", &first);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn manages_channels_and_categories() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("manages_channels_and_categories").await;
    // Channels and categories, which her Crew role may manage: one made
    // shows once its CHANNEL_CREATE comes, with Discord's name for it.
    use backcord_discord::service::ChannelSettings;
    let named = |name: &str| ChannelSettings {
        name: name.into(),
        ..Default::default()
    };
    let shelf = discord
        .create_channel(&guild, 4, None, None, &named("Shelf"), &[])
        .await
        .unwrap();
    let plans = discord
        .create_channel(
            &guild,
            0,
            Some(&shelf),
            None,
            &ChannelSettings {
                topic: "What's next".into(),
                slowmode: 30,
                ..named("Plans For Later")
            },
            &[],
        )
        .await
        .unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| {
        snapshot.servers[0]
            .text_channels
            .iter()
            .any(|channel| channel.id == plans)
    })
    .await;
    let listed = &snapshot.servers[0];
    assert_eq!(listed.categories[&shelf].name, "Shelf");
    let made = listed
        .text_channels
        .iter()
        .find(|channel| channel.id == plans)
        .unwrap();
    assert_eq!(made.name, "plans-for-later");
    assert_eq!(made.parent.as_deref(), Some(shelf.as_str()));
    let settings = discord.channel_settings(&plans).await.unwrap();
    assert_eq!(
        (settings.topic.as_str(), settings.slowmode, settings.nsfw),
        ("What's next", 30, false)
    );

    // Changing it, as its settings do, and copying it, as Duplicate Channel
    // does, with its category and settings.
    discord
        .edit_channel(
            &plans,
            &settings,
            &ChannelSettings {
                name: "plans".into(),
                topic: "Soon".into(),
                slowmode: 0,
                nsfw: true,
                archive_after: 10080,
                ..settings.clone()
            },
        )
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot.servers[0]
            .text_channels
            .iter()
            .any(|channel| channel.id == plans && channel.name == "plans")
    })
    .await;
    let copy = discord
        .create_channel(&guild, 0, None, Some(&plans), &named("plans-copy"), &[])
        .await
        .unwrap();
    let copied = discord.channel_settings(&copy).await.unwrap();
    assert_eq!(
        (copied.name.as_str(), copied.topic.as_str(), copied.nsfw),
        ("plans-copy", "Soon", true)
    );
    // Hide After Inactivity, kept and copied, and only Discord's choices.
    assert_eq!(copied.archive_after, 10080);
    assert!(
        discord
            .edit_channel(
                &copy,
                &copied,
                &ChannelSettings {
                    archive_after: 99,
                    ..copied.clone()
                }
            )
            .await
            .is_err()
    );
    let snapshot = snapshot_where(&discord, |snapshot| {
        snapshot.servers[0]
            .text_channels
            .iter()
            .any(|channel| channel.id == copy)
    })
    .await;
    assert_eq!(
        snapshot.servers[0]
            .text_channels
            .iter()
            .find(|channel| channel.id == copy)
            .unwrap()
            .parent
            .as_deref(),
        Some(shelf.as_str())
    );

    // Deleting a category leaves its channels outside any; then they go too.
    discord.delete_channel(&shelf).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        let listed = &snapshot.servers[0];
        !listed.categories.contains_key(&shelf)
            && listed
                .text_channels
                .iter()
                .filter(|channel| channel.id == plans || channel.id == copy)
                .all(|channel| channel.parent.is_none())
    })
    .await;
    discord.delete_channel(&plans).await.unwrap();
    discord.delete_channel(&copy).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        !snapshot.servers[0]
            .text_channels
            .iter()
            .any(|channel| channel.id == plans || channel.id == copy)
    })
    .await;
    assert!(
        discord
            .create_channel(&guild, 0, None, None, &named(""), &[])
            .await
            .is_err()
    );

    // A voice channel's settings, within the server's boost level, and
    // the regions it may be set to, deprecated ones left out.
    let regions = discord.voice_regions(&guild).await.unwrap();
    let ids: Vec<_> = regions.iter().map(|region| region.id.as_str()).collect();
    assert_eq!(ids, ["rotterdam", "milan"]);
    let lounge = discord
        .create_channel(&guild, 2, None, None, &named("Back Room"), &[])
        .await
        .unwrap();
    let was = discord.channel_settings(&lounge).await.unwrap();
    assert_eq!(
        (was.kind, was.bitrate, was.user_limit, was.region.as_deref()),
        (2, 64_000, 0, None)
    );
    assert_eq!(was.video_quality, 1, "Auto when Discord leaves it out");
    let voice = ChannelSettings {
        user_limit: 5,
        bitrate: 96_000,
        region: Some("milan".into()),
        video_quality: 2,
        ..was.clone()
    };
    discord.edit_channel(&lounge, &was, &voice).await.unwrap();
    assert_eq!(discord.channel_settings(&lounge).await.unwrap(), voice);
    let louder = ChannelSettings {
        bitrate: 128_000,
        ..voice.clone()
    };
    assert!(
        discord
            .edit_channel(&lounge, &voice, &louder)
            .await
            .is_err(),
        "past level 0's 96 kbps"
    );

    // Announcement Channel, only in a Community server.
    let text = discord
        .create_channel(&guild, 0, None, None, &named("news"), &[])
        .await
        .unwrap();
    let was = discord.channel_settings(&text).await.unwrap();
    let news = ChannelSettings {
        kind: 5,
        ..was.clone()
    };
    assert!(discord.edit_channel(&text, &was, &news).await.is_err());
    control(
        server,
        "POST",
        "/_control/guild",
        r#"{"features": ["COMMUNITY"]}"#,
    );
    discord.edit_channel(&text, &was, &news).await.unwrap();
    assert_eq!(discord.channel_settings(&text).await.unwrap().kind, 5);
    // The other kinds, a private one with its overwrites; a forum's copy
    // has its tags.
    let hidden = backcord_discord::ready::Overwrite {
        id: guild.clone(),
        member: false,
        allow: 0,
        deny: backcord_discord::ready::permission::VIEW_CHANNEL,
    };
    let known = snapshot_where(&discord, |snapshot| snapshot.user_id.is_some()).await;
    let ideas = known.servers[0]
        .text_channels
        .iter()
        .find(|channel| channel.name == "ideas")
        .map(|channel| channel.id.clone())
        .unwrap();
    let private = [
        hidden,
        backcord_discord::ready::Overwrite {
            id: known.user_id.clone().unwrap(),
            member: true,
            allow: backcord_discord::ready::permission::VIEW_CHANNEL,
            deny: 0,
        },
    ];
    for kind in [5, 13] {
        let made = discord
            .create_channel(&guild, kind, None, None, &named("more"), &[])
            .await
            .unwrap();
        assert_eq!(discord.channel_settings(&made).await.unwrap().kind, kind);
        discord.delete_channel(&made).await.unwrap();
    }
    let forum = discord
        .create_channel(&guild, 15, None, None, &named("ideas"), &private)
        .await
        .unwrap();
    let copy = discord
        .create_channel(&guild, 0, None, Some(&ideas), &named("ideas-copy"), &[])
        .await
        .unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| {
        let listed = &snapshot.servers[0].server;
        listed.channel(&forum).is_some() && listed.channel(&copy).is_some()
    })
    .await;
    let made = |id: &str| snapshot.servers[0].server.channel(id).unwrap().clone();
    let tags = |id: &str| {
        let forum = made(id).forum.expect("a forum");
        let names: Vec<_> = forum.tags.iter().map(|tag| tag.name.clone()).collect();
        (names, forum.reaction, forum.by_creation, forum.gallery)
    };
    assert!(!tags(&ideas).0.is_empty());
    assert_eq!(tags(&copy), tags(&ideas));
    assert_eq!(made(&forum).overwrites.as_slice(), private);
    discord.delete_channel(&copy).await.unwrap();
    discord.delete_channel(&forum).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot.servers[0]
            .text_channels
            .iter()
            .any(|channel| channel.id == text && channel.announcement)
    })
    .await;

    // Publishing her message there, once; following it needs Manage
    // Webhooks in the channel chosen, which her Crew role gives.
    let sent = discord
        .send(&guild, &text, "Big news", sending("news-1", None), vec![])
        .await
        .unwrap();
    discord.publish(&text, &sent.id).await.unwrap();
    assert!(discord.publish(&text, &sent.id).await.is_err(), "published");
    let published: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/crossposts", "")).unwrap();
    assert_eq!(published, std::slice::from_ref(&sent.id));
    assert!(
        discord.publish(&plans, "1").await.is_err(),
        "not announcements"
    );
    discord.follow_announcements(&text, &general).await.unwrap();
    let followed: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/followers", "")).unwrap();
    assert_eq!(
        followed,
        serde_json::json!([{"channel": text, "webhook_channel_id": general}])
    );
    // Discord makes the follow a webhook in the channel chosen, which
    // Channels Followed lists with its source, and Unfollow deletes.
    let hooks = discord.webhooks(&guild).await.unwrap();
    let follow = hooks.iter().find(|hook| hook.kind == 2).unwrap();
    assert_eq!(
        (follow.channel.as_str(), follow.source_guild.as_deref()),
        (general.as_str(), Some("Server"))
    );
    assert!(follow.source_channel.is_some());
    discord.delete_webhook(&follow.id).await.unwrap();
    assert!(
        !discord
            .webhooks(&guild)
            .await
            .unwrap()
            .iter()
            .any(|hook| hook.kind == 2)
    );
}

/// Someone leaving "Server" goes from its member list, its count and
/// Members at once, though Discord sends GUILD_MEMBER_REMOVE alone, with no
/// operation on the list's rows; joining again, they're back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn who_leaves_or_joins_shows_at_once() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("who_leaves_or_joins_shows_at_once").await;
    let dave = "1400000000000000004";
    let mut live = discord.live();
    discord.view(&guild, Some(&general));
    let lists_dave = |live: Live| match live {
        Live::Members {
            channel, members, ..
        } if channel == general => Some(members.iter().any(|member| member.user_id == dave)),
        _ => None,
    };
    live_where(&mut live, |live| lists_dave(live).filter(|listed| *listed)).await;
    // The subscription asks for everyone's comings and goings.
    let subscribed: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/member-updates", "")).unwrap();
    assert!(subscribed.contains(&guild), "{subscribed:?}");
    let count = |snapshot: &Snapshot| {
        snapshot
            .servers
            .iter()
            .find(|server| server.id == guild)
            .and_then(|server| server.member_count)
    };
    let before = count(&discord.snapshots().borrow()).unwrap();

    post_control(server, "/_control/member-leaves", dave);
    live_where(&mut live, |live| match live {
        Live::ServerMemberLeft { guild: left, user } if left == guild && user == dave => Some(()),
        _ => None,
    })
    .await;
    live_where(&mut live, |live| lists_dave(live).filter(|listed| !*listed)).await;
    snapshot_where(&discord, |snapshot| count(snapshot) == Some(before - 1)).await;

    post_control(server, "/_control/member-joins", dave);
    live_where(&mut live, |live| lists_dave(live).filter(|listed| *listed)).await;
    snapshot_where(&discord, |snapshot| count(snapshot) == Some(before)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn acts_from_a_members_menu() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        general,
        bob,
        ..
    } = Fixture::start("acts_from_a_members_menu").await;
    let me = snapshot.user_id.clone().unwrap();
    // A member's menu. Alice is Staff: she renames herself, and Dave, who
    // has no role, but not Carol, a Lead above her. Each change comes back
    // as GUILD_MEMBER_UPDATE, and the member list follows.
    let (carol, dave) = ("1400000000000000003", "1400000000000000004");
    let mods = "1400000000000000110";
    let mut members = discord.live();
    discord.view(&guild, Some(&general));
    let listed =
        |live: Live,
         check: &dyn Fn(Option<&backcord_discord::member_list::ListedMember>) -> bool| {
            let Live::Members {
                channel, members, ..
            } = live
            else {
                return None;
            };
            (channel == general && check(members.iter().find(|member| member.user_id == dave)))
                .then_some(())
        };
    discord.set_member_nick(&guild, &me, "Ally").await.unwrap();
    discord
        .set_member_nick(&guild, dave, "Davey")
        .await
        .unwrap();
    assert!(discord.set_member_nick(&guild, carol, "Caz").await.is_err());
    live_where(&mut members, |live| {
        listed(live, &|dave| dave.is_some_and(|dave| dave.name == "Davey"))
    })
    .await;
    assert_eq!(discord.name(&guild, &me).as_deref(), Some("Ally"));

    // Roles below hers she gives and takes; Dave moves under Mods and
    // takes its colour.
    discord.member_role(&guild, dave, mods, true).await.unwrap();
    live_where(&mut members, |live| {
        listed(live, &|dave| {
            dave.is_some_and(|dave| {
                dave.group.starts_with("Mods")
                    && dave.color == Some(3447003)
                    && dave.roles.contains(&mods.to_owned())
            })
        })
    })
    .await;
    for above in ["1400000000000000113", "1400000000000000114"] {
        assert!(
            discord
                .member_role(&guild, dave, above, true)
                .await
                .is_err(),
            "{above}"
        );
    }
    discord
        .member_role(&guild, dave, mods, false)
        .await
        .unwrap();
    live_where(&mut members, |live| {
        listed(live, &|dave| {
            dave.is_some_and(|dave| !dave.group.starts_with("Mods"))
        })
    })
    .await;

    // A timeout, with its reason in the audit log, and its end.
    let soon = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 60_000;
    discord
        .time_out(&guild, dave, Some(soon), "spam, ☕")
        .await
        .unwrap();
    live_where(&mut members, |live| {
        listed(live, &|dave| {
            dave.is_some_and(|dave| dave.timed_out_until.is_some())
        })
    })
    .await;
    assert!(
        discord
            .time_out(&guild, carol, Some(soon), "")
            .await
            .is_err()
    );
    discord.time_out(&guild, dave, None, "").await.unwrap();
    live_where(&mut members, |live| {
        listed(live, &|dave| {
            dave.is_some_and(|dave| dave.timed_out_until.is_none())
        })
    })
    .await;

    // A kick and a ban take him off the list; the owner can't be.
    assert!(discord.kick(&guild, &bob, "").await.is_err());
    discord.kick(&guild, dave, "").await.unwrap();
    live_where(&mut members, |live| listed(live, &|dave| dave.is_none())).await;
    post_control(server, "/_control/members-reset", "");
    live_where(&mut members, |live| listed(live, &|dave| dave.is_some())).await;
    discord.ban(&guild, dave, 3600, "raids").await.unwrap();
    live_where(&mut members, |live| listed(live, &|dave| dave.is_none())).await;
    let audit: serde_json::Value =
        serde_json::from_str(&self::control(server, "GET", "/_control/audit-log", "")).unwrap();
    assert_eq!(
        audit,
        serde_json::json!([
            {"action": "timeout", "user": dave, "reason": "spam, ☕"},
            {"action": "timeout-removed", "user": dave, "reason": null},
            {"action": "kick", "user": dave, "reason": null},
            {"action": "ban", "user": dave, "reason": "raids"},
        ])
    );
    post_control(server, "/_control/members-reset", "");
    live_where(&mut members, |live| listed(live, &|dave| dave.is_some())).await;
    assert_eq!(discord.name(&guild, &me).as_deref(), Some("Alice"));
}

/// Changing "Server"'s profile in its settings as Discord's client does,
/// which Crew's Manage Server allows, and confirming with 2FA what Discord
/// holds back; part of [`talks_to_the_fake_server`], whose session it
/// shares. It puts "Server" and its members back after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_server_settings_as_discords_client_does() {
    let fixture = Fixture::start("changes_server_settings_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use backcord_discord::mfa::Method;
    use serde_json::json;
    let profile = discord.guild_profile(guild).await.unwrap();
    assert_eq!(
        (profile.name.as_str(), profile.description.as_str()),
        ("Server", "")
    );
    assert!(profile.icon.is_some());
    // As many online as the member list and the server's card count.
    assert_eq!(profile.online, Some(3), "Dave is offline");
    assert_eq!(
        discord.guild_preview(guild).await.unwrap().online,
        profile.online
    );
    // The card of Bob's tag shows the same profile, with its counts. A
    // server that shows its profile only to its members is private, and one
    // Discord doesn't know is a failure, which isn't kept.
    let card = discord
        .tag_server(guild)
        .await
        .unwrap()
        .expect("its profile");
    assert_eq!(card.name, "Server");
    assert!(card.members.is_some_and(|members| members > 1));
    assert_eq!(card.online, profile.online);
    let private = discord.tag_server("1400000000000000990").await.unwrap();
    assert_eq!(private, None, "a private server");
    assert!(discord.tag_server("1400000000000000999").await.is_err());

    // Discord's own words for a field it refuses.
    let refused = discord
        .save_guild_profile(guild, &json!({"name": "S"}))
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Name: Must be between 2 and 100 in length."
    );
    let saved = discord
        .save_guild_profile(
            guild,
            &json!({"name": "Crew", "description": "Where we talk", "icon": null}),
        )
        .await
        .unwrap();
    assert_eq!(
        (saved.name.as_str(), saved.description.as_str(), saved.icon),
        ("Crew", "Where we talk", None)
    );
    let saved = discord
        .save_guild_profile(
            guild,
            &json!({
                "brand_color_primary": "#e81d1e",
                "traits": [{"label": "Chill", "position": 0, "emoji_name": "penguin"}],
                "visibility": 2,
            }),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            saved.banner.as_deref(),
            saved.visibility,
            saved.discoverable
        ),
        (Some("#e81d1e"), Some(2), false)
    );
    assert_eq!(
        (
            saved.traits[0].label.as_str(),
            saved.traits[0].emoji.as_deref()
        ),
        ("Chill", Some("penguin"))
    );
    snapshot_where(discord, |snapshot| {
        snapshot
            .servers
            .iter()
            .any(|known| known.id == guild && known.name == "Crew" && known.icon.is_none())
    })
    .await;
    // The tag's card asked a moment ago, and shows what it was told then.
    assert_eq!(
        discord
            .tag_server(guild)
            .await
            .unwrap()
            .map(|card| card.name),
        Some("Server".into())
    );

    // Once "Server" requires 2FA for moderation, a kick waits for her to
    // confirm, and goes again with the token; a wrong code leaves the
    // prompt open.
    post_control(
        server,
        "/_control/mfa",
        r#"{"methods": ["totp", "backup"]}"#,
    );
    let dave = "1400000000000000004";
    let mut live = discord.live();
    let required = |live: Live| match live {
        Live::MfaRequired { id, methods } => Some((id, methods)),
        _ => None,
    };
    let kick = tokio::spawn({
        let (discord, guild) = (discord.clone(), guild.to_owned());
        async move {
            discord
                .stepping_up(|| discord.kick(&guild, dave, "spam"))
                .await
        }
    });
    let (id, methods) = live_where(&mut live, required).await;
    assert_eq!(methods, [Method::Totp, Method::Backup]);
    let wrong = discord
        .finish_mfa(id, Method::Totp, "000000")
        .await
        .unwrap_err();
    assert_eq!(
        wrong.to_string(),
        "That didn't work. Check it and try again."
    );
    discord
        .finish_mfa(id, Method::Totp, "123456")
        .await
        .unwrap();
    kick.await.unwrap().unwrap();

    // Cancelling fails what waits.
    let save = tokio::spawn({
        let (discord, guild) = (discord.clone(), guild.to_owned());
        async move {
            let body = json!({"name": "Server"});
            discord
                .stepping_up(|| discord.save_guild_profile(&guild, &body))
                .await
        }
    });
    let (id, _) = live_where(&mut live, required).await;
    discord.cancel_mfa(id);
    let cancelled = save.await.unwrap().unwrap_err();
    assert!(cancelled.is::<backcord_discord::mfa::Cancelled>());
    assert_eq!(
        cancelled.to_string(),
        "Two-factor authentication was cancelled."
    );
    let tried: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/mfa", "")).unwrap();
    assert_eq!(
        tried,
        json!([{"mfa_type": "totp", "data": "000000"}, {"mfa_type": "totp", "data": "123456"}])
    );
    post_control(server, "/_control/mfa?off", "");

    // Engagement: the fields Discord's page sends, each as GUILD_UPDATE
    // brings it back.
    let settings = discord.guild_settings(guild).await.unwrap();
    assert_eq!(
        (
            settings.system_channel.as_deref(),
            settings.afk_timeout,
            settings.premium_tier
        ),
        (Some("1400000000000000102"), 300, 0)
    );
    let lounge = "1400000000000000103";
    let saved = discord
        .save_guild_settings(
            guild,
            &json!({"system_channel_flags": 5, "default_message_notifications": 0,
                "afk_channel_id": lounge, "afk_timeout": 900}),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            saved.system_flags,
            saved.default_notifications,
            saved.afk_channel.as_deref(),
            saved.afk_timeout
        ),
        (5, 0, Some(lounge), 900)
    );
    // Access: the rules new members agree to, none at first, then off with
    // the rules kept; and whether the server is age-restricted.
    use backcord_discord::membership;
    let form = discord.member_form(guild).await.unwrap();
    assert!(form.is_null());
    let rules = ["Be kind".to_owned()];
    let body = membership::rules_body(&form, false, true, &rules);
    let form = discord.save_member_form(guild, &body).await.unwrap();
    assert_eq!(membership::rules(&form), rules);
    let gated = discord.guild_settings(guild).await.unwrap();
    let gate = "MEMBER_VERIFICATION_GATE_ENABLED";
    assert!(gated.features.iter().any(|feature| feature == gate));
    let body = membership::rules_body(&form, true, false, &rules);
    discord.save_member_form(guild, &body).await.unwrap();
    let form = discord.member_form(guild).await.unwrap();
    assert_eq!(membership::rules(&form), rules);
    assert!(!settings.age_restricted);
    for (level, restricted) in [(3, true), (0, false)] {
        let saved = discord
            .save_guild_settings(guild, &json!({"owner_configured_content_level": level}))
            .await
            .unwrap();
        assert_eq!(saved.age_restricted, restricted);
    }
    // Official Messages: the colour, 0 to 0xffffff, or null for the default.
    assert_eq!(settings.official_color, None);
    let saved = discord
        .save_guild_settings(guild, &json!({"official_message_color": 0xe0_30_30}))
        .await
        .unwrap();
    assert_eq!(saved.official_color, Some(0xe0_30_30));
    assert!(
        discord
            .save_guild_settings(guild, &json!({"official_message_color": 0x1_00_00_00}))
            .await
            .is_err()
    );
    let saved = discord
        .save_guild_settings(guild, &json!({"official_message_color": null}))
        .await
        .unwrap();
    assert_eq!(saved.official_color, None);
    live_where(&mut live, |live| match live {
        Live::ServerSettings {
            guild: changed,
            settings,
        } if changed == guild && settings.afk_timeout == 900 => Some(()),
        _ => None,
    })
    .await;

    // What tops its channel list: a moving banner, and 31 boosts on the
    // progress bar.
    snapshot_where(discord, |snapshot| {
        snapshot.servers.iter().any(|known| {
            known.id == guild
                && known.boost_bar
                && known.boosts == 31
                && known
                    .banner
                    .as_deref()
                    .is_some_and(|banner| banner.contains("/a_serverbanner"))
        })
    })
    .await;

    // Boost Perks: a banner waits for level 2.
    let dot = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    assert!(
        discord
            .save_guild_settings(guild, &json!({"banner": dot}))
            .await
            .is_err()
    );
    post_control(server, "/_control/guild", r#"{"premium_tier": 2}"#);
    let saved = discord
        .save_guild_settings(
            guild,
            &json!({"banner": dot, "premium_progress_bar_enabled": true}),
        )
        .await
        .unwrap();
    let banner = saved.banner.expect("a banner at level 2");
    assert!(banner.contains(&format!("/banners/{guild}/")));
    assert!(saved.progress_bar);
    snapshot_where(discord, |snapshot| {
        snapshot.servers.iter().any(|known| {
            known.id == guild
                && known
                    .banner
                    .as_deref()
                    .is_some_and(|banner| !banner.contains("/a_serverbanner"))
        })
    })
    .await;

    // Server Tag: refused until the server's boosts unlock it, then made
    // whole, its badge drawn again, and taken off.
    let tag = discord.guild_tag(guild).await.unwrap();
    assert_eq!((tag.tag.as_deref(), tag.badge), (Some("BOB"), 0));
    let crew = json!({"tag": "CREW", "badge": 21, "badge_color_primary": "#ff1c90",
                      "badge_color_secondary": "#ff7fc0"});
    assert!(discord.save_guild_tag(guild, &crew).await.is_err());
    post_control(
        server,
        "/_control/guild",
        r#"{"premium_tier": 3, "features": ["GUILD_TAGS", "VANITY_URL"]}"#,
    );
    snapshot_where(discord, |snapshot| {
        snapshot
            .servers
            .iter()
            .any(|known| known.id == guild && known.guild_tags)
    })
    .await;
    let refused = discord
        .save_guild_tag(guild, &json!({"tag": "CREWS"}))
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Tag: Must be between 2 and 4 in length."
    );
    let saved = discord.save_guild_tag(guild, &crew).await.unwrap();
    assert_eq!(
        (
            saved.tag.as_deref(),
            saved.badge,
            saved.secondary.as_deref()
        ),
        (Some("CREW"), 21, Some("#ff7fc0"))
    );
    assert!(
        saved
            .badge_url
            .is_some_and(|url| url.contains(&format!("/clan-badges/{guild}/")))
    );
    let off = discord
        .save_guild_tag(guild, &json!({"tag": null}))
        .await
        .unwrap();
    assert_eq!(off.tag, None);

    // Boost Perks' Custom Invite Link: a code that's taken is refused (code
    // 50020); one set comes back by GUILD_UPDATE, and comes off.
    let vanity = discord.vanity(guild).await.unwrap();
    assert_eq!((vanity.code, vanity.uses), (None, 0));
    let taken = discord
        .save_vanity(guild, Some("server"))
        .await
        .unwrap_err();
    assert_eq!(taken.to_string(), "This invite is invalid or has expired.");
    let set = discord.save_vanity(guild, Some("crew-hq")).await.unwrap();
    assert_eq!((set.code.as_deref(), set.uses), (Some("crew-hq"), 0));
    live_where(&mut live, |live| match live {
        Live::ServerSettings {
            guild: changed,
            settings,
        } if changed == guild && settings.vanity_code.as_deref() == Some("crew-hq") => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        discord
            .guild_settings(guild)
            .await
            .unwrap()
            .vanity_code
            .as_deref(),
        Some("crew-hq")
    );
    assert_eq!(discord.save_vanity(guild, None).await.unwrap().code, None);

    post_control(server, "/_control/guild-reset", "");
    post_control(server, "/_control/members-reset", "");
    snapshot_where(discord, |snapshot| {
        snapshot
            .servers
            .iter()
            .any(|known| known.id == guild && known.name == "Server")
    })
    .await;
}

/// Making, changing, moving and deleting a role in "Server"'s Roles as
/// Discord's client does, below Staff, her highest; part of
/// [`talks_to_the_fake_server`], whose session it shares. It puts the roles
/// and members back after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_roles_as_discords_client_does() {
    let fixture = Fixture::start("changes_roles_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use serde_json::json;
    let (staff, leads, crew, bots, mods) = (
        "1400000000000000114",
        "1400000000000000113",
        "1400000000000000112",
        "1400000000000000111",
        "1400000000000000110",
    );
    let (alice, dave) = ("1400000000000000001", "1400000000000000004");
    let names = |roles: &[backcord_discord::server_settings::Role]| -> Vec<String> {
        roles.iter().map(|role| role.name.clone()).collect()
    };
    let page = discord.roles_page(guild).await.unwrap();
    assert_eq!(
        names(&page.roles),
        ["Leads", "Staff", "Crew", "Bots", "Mods", "@everyone"]
    );
    assert_eq!(page.counts.get(staff), Some(&1));

    // A new role starts at the bottom, above @everyone.
    let mut live = discord.live();
    let body = json!({"name": "new role", "color": 0,
        "colors": {"primary_color": 0, "secondary_color": null, "tertiary_color": null},
        "permissions": "0"});
    let made = discord.create_role(guild, &body).await.unwrap().id;
    live_where(&mut live, |live| match live {
        Live::ServerRole { role, .. } if role.id == made => Some(()),
        _ => None,
    })
    .await;

    // Saving moves it first, then changes it whole, permissions as a
    // decimal string; a permission she doesn't hold is refused.
    let positions = [
        (made.clone(), 3),
        (bots.to_owned(), 2),
        (mods.to_owned(), 1),
    ];
    let role = json!({"name": "Helpers", "permissions": "1024", "color": 3447003,
        "colors": {"primary_color": 3447003, "secondary_color": null, "tertiary_color": null},
        "hoist": true, "mentionable": false, "unicode_emoji": null});
    discord
        .save_roles(guild, &positions, Some((&made, &role)))
        .await
        .unwrap();
    let page = discord.roles_page(guild).await.unwrap();
    assert_eq!(
        names(&page.roles),
        [
            "Leads",
            "Staff",
            "Crew",
            "Helpers",
            "Bots",
            "Mods",
            "@everyone"
        ]
    );
    let helpers = page.roles.iter().find(|known| known.id == made).unwrap();
    assert_eq!(
        (helpers.permissions, helpers.color, helpers.hoist),
        (1024, 3447003, true)
    );
    let admin = json!({"permissions": "8"});
    assert!(
        discord
            .save_roles(guild, &[], Some((&made, &admin)))
            .await
            .is_err()
    );
    // Leads, above her, stays put; listing it where it is goes.
    assert!(
        discord
            .save_roles(guild, &[(leads.to_owned(), 1)], None)
            .await
            .is_err()
    );
    discord
        .save_roles(guild, &[(leads.to_owned(), 6), (crew.to_owned(), 4)], None)
        .await
        .unwrap();

    // Links: Crew's requirement, which she clears; Leads' aren't hers to.
    let crews = discord.role_requirements(guild, crew).await.unwrap();
    assert_eq!(crews.len(), 1);
    assert_eq!(crews[0][0].connection, "twitch");
    assert_eq!(crews[0][0].field.as_deref(), Some("account_age"));
    assert_eq!(
        (crews[0][0].operator, crews[0][0].value.as_deref()),
        (Some(2), Some("30"))
    );
    assert!(discord.clear_role_requirements(guild, leads).await.is_err());
    discord.clear_role_requirements(guild, crew).await.unwrap();
    assert!(
        discord
            .role_requirements(guild, crew)
            .await
            .unwrap()
            .is_empty()
    );

    // Members: Staff's are hers to see, Helpers' to change.
    assert_eq!(discord.role_members(guild, staff).await.unwrap(), [alice]);
    discord
        .add_role_members(guild, &made, &[dave.to_owned()])
        .await
        .unwrap();
    assert_eq!(discord.role_members(guild, &made).await.unwrap(), [dave]);
    assert_eq!(
        discord.role_member_counts(guild).await.unwrap().get(&made),
        Some(&1)
    );
    discord
        .remove_role_member(guild, &made, dave)
        .await
        .unwrap();
    assert!(discord.role_members(guild, &made).await.unwrap().is_empty());

    discord.delete_role(guild, &made).await.unwrap();
    live_where(&mut live, |live| match live {
        Live::ServerRoleDeleted { role, .. } if role == made => Some(()),
        _ => None,
    })
    .await;
    post_control(server, "/_control/roles-reset", "");
    post_control(server, "/_control/members-reset", "");
}

/// Changing #general's overwrites as Channel Permissions does: one at a
/// time, taking one off, and syncing with the category; part of
/// [`talks_to_the_fake_server`], whose session it shares. It puts the
/// channels' overwrites back after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_channel_permissions_as_discords_client_does() {
    let fixture = Fixture::start("changes_channel_permissions_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use backcord_discord::ready::{Overwrite, permission};
    let (general, crew) = ("1400000000000000102", "1400000000000000112");
    let overwrites = |known: &backcord_discord::service::Snapshot| -> Option<Vec<Overwrite>> {
        let server = known.servers.iter().find(|server| server.id == guild)?;
        Some(server.channel(general)?.overwrites.to_vec())
    };
    let allowed = Overwrite {
        id: crew.into(),
        member: false,
        allow: permission::VIEW_CHANNEL,
        deny: permission::SEND_MESSAGES,
    };
    discord
        .put_overwrites(general, std::slice::from_ref(&allowed))
        .await
        .unwrap();
    snapshot_where(discord, |known| {
        overwrites(known) == Some(vec![allowed.clone()])
    })
    .await;

    // Only what she holds herself, as Discord checks.
    let threads = Overwrite {
        allow: permission::MANAGE_THREADS,
        ..allowed.clone()
    };
    assert!(discord.put_overwrites(general, &[threads]).await.is_err());

    discord.delete_overwrite(general, crew).await.unwrap();
    snapshot_where(discord, |known| overwrites(known) == Some(vec![])).await;
    let everyone = Overwrite {
        id: guild.into(),
        member: false,
        allow: 0,
        deny: 0,
    };
    discord
        .sync_overwrites(general, std::slice::from_ref(&everyone))
        .await
        .unwrap();
    snapshot_where(discord, |known| {
        overwrites(known) == Some(vec![everyone.clone()])
    })
    .await;

    // An empty body takes every channel's overwrites off.
    post_control(server, "/_control/hide-from-bots", "");
    snapshot_where(discord, |known| overwrites(known) == Some(vec![])).await;
}

/// Safety Setup and Bans in Server Settings, as Discord's client uses
/// them; part of [`talks_to_the_fake_server`], whose session it shares.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn moderates_as_discords_client_does() {
    let fixture = Fixture::start("moderates_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use backcord_discord::mfa::Method;
    use serde_json::json;
    // Safety Setup's levels, saved with the guild's PATCH.
    let settings = discord
        .save_guild_settings(
            guild,
            &json!({"verification_level": 3, "explicit_content_filter": 1}),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            settings.verification_level,
            settings.explicit_content_filter
        ),
        (3, 1)
    );
    post_control(server, "/_control/guild", r#"{"features": ["COMMUNITY"]}"#);
    assert!(
        discord
            .save_guild_settings(guild, &json!({"verification_level": 0}))
            .await
            .is_err(),
        "a Community server can't have none"
    );
    // Activity Alerts take a channel, then turn off and on.
    let off = json!({"features": ["COMMUNITY", "RAID_ALERTS_DISABLED"]});
    let on = json!({"features": ["COMMUNITY"]});
    assert!(discord.save_guild_settings(guild, &on).await.is_err());
    let settings = discord
        .save_guild_settings(guild, &json!({"safety_alerts_channel_id": fixture.general}))
        .await
        .unwrap();
    assert_eq!(
        settings.safety_alerts_channel.as_deref(),
        Some(fixture.general.as_str())
    );
    let settings = discord.save_guild_settings(guild, &off).await.unwrap();
    assert!(
        settings
            .features
            .iter()
            .any(|f| f == "RAID_ALERTS_DISABLED")
    );
    let settings = discord.save_guild_settings(guild, &on).await.unwrap();
    assert_eq!(settings.features, ["COMMUNITY"]);

    // Only the owner, with 2FA on, has moderators need it, and confirms.
    assert!(discord.set_mfa_level(guild, 1).await.is_err());
    post_control(
        server,
        "/_control/guild",
        r#"{"owner": "1400000000000000001", "alice_mfa": true, "features": []}"#,
    );
    snapshot_where(discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| account.mfa_enabled)
    })
    .await;
    let mut live = discord.live();
    let set = tokio::spawn({
        let (discord, guild) = (discord.clone(), guild.to_owned());
        async move {
            discord
                .stepping_up(|| discord.set_mfa_level(&guild, 1))
                .await
        }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    discord
        .finish_mfa(id, Method::Totp, "123456")
        .await
        .unwrap();
    set.await.unwrap().unwrap();
    assert_eq!(discord.guild_settings(guild).await.unwrap().mfa_level, 1);
    post_control(server, "/_control/guild-reset", "");
    snapshot_where(discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| !account.mfa_enabled)
    })
    .await;

    // Bans, a page at a time by id, and Discord's search by name or id.
    let (mallory, trent) = ("1400000000000000901", "1400000000000000902");
    let bans = discord.bans(guild, None).await.unwrap();
    let listed: Vec<(&str, &str, Option<&str>)> = bans
        .iter()
        .map(|ban| {
            (
                ban.user.id.as_str(),
                ban.user.username.as_str(),
                ban.reason.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (mallory, "mallory", Some("Spamming invites in #general")),
            (trent, "trent_42", None)
        ]
    );
    let after = discord.bans(guild, Some(mallory)).await.unwrap();
    assert_eq!(after.len(), 1);
    let found = discord.search_bans(guild, "MAL").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].user.global_name.as_deref(), Some("Mallory"));
    let found = discord
        .search_bans(guild, &format!("nobody, {trent}"))
        .await
        .unwrap();
    assert_eq!(found[0].user.id, trent);

    // Revoke Ban, which GUILD_BAN_REMOVE follows.
    discord.unban(guild, mallory).await.unwrap();
    live_where(&mut live, |live| match live {
        Live::ServerBan {
            ban, banned: false, ..
        } if ban.user.id == mallory => Some(()),
        _ => None,
    })
    .await;
    assert!(
        discord.unban(guild, mallory).await.is_err(),
        "no longer banned"
    );

    // Audit Log, newest first: the unban, then the 2FA requirement and
    // the levels set above.
    let actions = |log: &serde_json::Value| -> Vec<u64> {
        log["audit_log_entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["action_type"].as_u64().unwrap())
            .collect()
    };
    let log = discord
        .audit_log(guild, None, None, None, None)
        .await
        .unwrap();
    let newest = &log["audit_log_entries"][0];
    assert_eq!(
        (newest["action_type"].as_u64(), newest["target_id"].as_str()),
        (Some(23), Some(mallory))
    );
    assert_eq!(newest["user_id"], "1400000000000000001");
    assert_eq!(actions(&log)[1..3], [1, 1]);
    assert_eq!(
        log["audit_log_entries"][1]["changes"][0]["key"],
        "mfa_level"
    );
    // By Bob, and by action.
    let bob = "1400000000000000002";
    let by_bob = discord
        .audit_log(guild, None, Some(bob), None, None)
        .await
        .unwrap();
    assert_eq!(actions(&by_bob), [24, 24, 22, 22, 13, 1]);
    assert!(
        by_bob["users"]
            .as_array()
            .unwrap()
            .iter()
            .any(|user| user["id"] == bob && user["username"] == "bob")
    );
    let bans = discord
        .audit_log(guild, None, None, Some(22), None)
        .await
        .unwrap();
    assert!(actions(&bans).iter().all(|action| *action == 22));
    // What was done to someone alone, as Mod View asks.
    let to_mallory = discord
        .audit_log(guild, None, None, None, Some(mallory))
        .await
        .unwrap();
    assert!(actions(&to_mallory).contains(&23));
    assert!(
        to_mallory["audit_log_entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["target_id"] == mallory)
    );
    // Fifty at a time, from before the last.
    post_control(server, "/_control/audit-entries", r#"{"count": 60}"#);
    let first = discord
        .audit_log(guild, None, Some(bob), None, None)
        .await
        .unwrap();
    assert_eq!(actions(&first).len(), 50);
    let last = first["audit_log_entries"][49]["id"].as_str().unwrap();
    let next = discord
        .audit_log(guild, Some(last), Some(bob), None, None)
        .await
        .unwrap();
    assert_eq!(actions(&next).len(), 16);
    post_control(server, "/_control/audit-reset", "");
    post_control(server, "/_control/members-reset", "");
}

/// Members and Invites in Server Settings, as Discord's client asks for
/// them; part of [`talks_to_the_fake_server`], whose session it shares.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn lists_members_and_invites_as_discords_client_does() {
    let fixture = Fixture::start("lists_members_and_invites_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use backcord_discord::api::MembersSearch;
    use serde_json::json;
    let search = |body: serde_json::Value| async move {
        match discord.members_search(guild, &body).await.unwrap() {
            MembersSearch::Found(found) => {
                backcord_discord::server_settings::parse_members_search(&found)
            }
            MembersSearch::Indexing(wait) => panic!("indexing for {wait} s"),
        }
    };
    let names = |found: &[backcord_discord::server_settings::FoundMember]| {
        found
            .iter()
            .map(|member| member.user.username.clone())
            .collect::<Vec<_>>()
    };
    // Newest first, with how each joined.
    let (found, total) = search(json!({"or_query": {}, "and_query": {}, "limit": 250})).await;
    assert_eq!(names(&found), ["dave", "carol", "alice", "bob"]);
    assert_eq!(total, Some(4));
    assert_eq!(
        (found[1].join_source, found[1].invite_code.as_deref()),
        (5, Some("carol1"))
    );
    assert!(found[1].unusual_dms_until > 0 && found[0].unusual_dms_until == 0);
    // By name or id, and in another order.
    let carol = found[1].user.id.clone();
    let (found, _) = search(json!({"or_query": {}, "and_query": {
        "usernames": {"or_query": ["BO"]}, "user_id": {"or_query": [carol]}}, "limit": 250}))
    .await;
    assert!(found.is_empty(), "both must match, as and_query asks");
    let (found, _) = search(
        json!({"or_query": {}, "and_query": {"usernames": {"or_query": ["bo", "car"]}},
               "limit": 250, "sort": 2}),
    )
    .await;
    assert_eq!(names(&found), ["bob", "carol"]);
    // Members' filters: those who joined since Carol did, and by their
    // join method.
    let (all, _) = search(json!({"or_query": {}, "and_query": {}, "limit": 250})).await;
    let (found, _) = search(json!({"or_query": {}, "and_query": {
        "guild_joined_at": {"range": {"gte": all[1].joined_at}}}, "limit": 250}))
    .await;
    assert_eq!(names(&found), ["dave", "carol"]);
    let (found, _) = search(json!({"or_query": {}, "and_query": {
        "join_source_type": {"or_query": [1, 2]}}, "limit": 250}))
    .await;
    assert!(found.is_empty(), "{:?}", names(&found));
    // Banning several at once: those Discord may ban, and the rest it
    // refuses; none at all is an error.
    let dave = all[0].user.id.clone();
    let bob = all[3].user.id.clone();
    let banned = discord
        .bulk_ban(guild, &[dave.clone(), bob], 0, "raid")
        .await
        .unwrap();
    assert_eq!(banned, std::slice::from_ref(&dave));
    assert!(discord.bulk_ban(guild, &[dave], 0, "").await.is_err());
    post_control(server, "/_control/members-reset", "");
    // Member Applications: Frank's waits with his answers, then is approved
    // and can't be decided again.
    let mut requests = discord.live();
    let (pending, total) = discord.join_requests(guild, "SUBMITTED").await.unwrap();
    assert_eq!((pending.len(), total), (1, 1));
    assert_eq!(pending[0].user, "Free Nitro");
    assert!(!pending[0].username.is_empty() && !pending[0].avatar.is_empty());
    assert_eq!(
        (pending[0].reviewed_ms, &pending[0].reviewed_by),
        (0, &None)
    );
    assert_eq!(
        pending[0].answers,
        [
            (
                "Why do you want to join?".to_owned(),
                "To meet people".to_owned()
            ),
            ("How did you find us?".to_owned(), "Search".to_owned()),
        ]
    );
    discord
        .act_on_join_request(guild, &pending[0].id, true)
        .await
        .unwrap();
    // The review comes back over the gateway, for an open page to follow.
    live_where(&mut requests, |live| match live {
        Live::ServerJoinRequest {
            id,
            status: Some(status),
            created: false,
            ..
        } if id == pending[0].id && status == "APPROVED" => Some(()),
        _ => None,
    })
    .await;
    assert!(
        discord
            .act_on_join_request(guild, &pending[0].id, false)
            .await
            .is_err()
    );
    assert_eq!(
        discord.join_requests(guild, "SUBMITTED").await.unwrap().1,
        0
    );
    let (approved, total) = discord.join_requests(guild, "APPROVED").await.unwrap();
    assert_eq!(total, 1);
    assert!(approved[0].reviewed_ms > 0);
    assert_eq!(approved[0].reviewed_by.as_deref(), Some("Alice"));
    // Soundboard: Bob's and Carol's, then Alice's, changed and deleted;
    // Bob's isn't hers to change.
    let sounds = discord.guild_sounds(guild).await.unwrap();
    assert_eq!(sounds.len(), 2);
    let bob = sounds[0].user.as_ref().unwrap();
    assert_eq!(bob.global_name.as_deref(), Some("Bob"));
    let ogg = "data:audio/ogg;base64,T2dnUw==";
    assert!(
        discord
            .save_guild_sound(guild, None, "x", 1.0, (None, None), Some(ogg))
            .await
            .is_err(),
        "a name of 2 to 32"
    );
    discord
        .save_guild_sound(guild, None, "Bell", 0.5, (None, Some("🔔")), Some(ogg))
        .await
        .unwrap();
    let sounds = discord.guild_sounds(guild).await.unwrap();
    let bell = sounds.iter().find(|sound| sound.name == "Bell").unwrap();
    assert_eq!(
        (
            bell.volume,
            bell.emoji_name.as_deref(),
            bell.user_id.as_deref()
        ),
        (0.5, Some("🔔"), Some("1400000000000000001"))
    );
    discord
        .save_guild_sound(
            guild,
            Some(&bell.id),
            "Gong",
            1.0,
            (sounds[0].emoji_id.as_deref(), None),
            None,
        )
        .await
        .unwrap();
    assert!(
        discord
            .save_guild_sound(guild, Some(&sounds[0].id), "Mine", 1.0, (None, None), None)
            .await
            .is_err()
    );
    let sounds = discord.guild_sounds(guild).await.unwrap();
    assert!(sounds.iter().any(|sound| sound.name == "Gong"));
    let gong = sounds.iter().find(|sound| sound.name == "Gong").unwrap();
    assert!(gong.emoji_id.is_some(), "a custom emoji is kept");
    assert_eq!(gong.emoji_id, sounds[0].emoji_id);
    discord.delete_guild_sound(guild, &gong.id).await.unwrap();
    assert_eq!(discord.guild_sounds(guild).await.unwrap().len(), 2);
    // Webhooks: one made and renamed, refused a forum and a long name, deleted.
    const IDEAS: &str = "1400000000000000106";
    assert!(discord.webhooks(guild).await.unwrap().is_empty());
    discord
        .create_webhook(&fixture.general, "Captain Hook")
        .await
        .unwrap();
    let hooks = discord.webhooks(guild).await.unwrap();
    assert_eq!(
        (
            hooks[0].name.as_str(),
            hooks[0].channel.as_str(),
            hooks[0].kind
        ),
        ("Captain Hook", fixture.general.as_str(), 1)
    );
    assert!(
        hooks[0]
            .url
            .as_deref()
            .is_some_and(|url| url.contains(&hooks[0].id))
    );
    assert_eq!(hooks[0].creator.as_deref(), Some("Alice"));
    discord
        .edit_webhook(&hooks[0].id, Some("Deploys"), None, None)
        .await
        .unwrap();
    assert!(
        discord
            .edit_webhook(&hooks[0].id, None, Some(IDEAS), None)
            .await
            .is_err()
    );
    assert!(
        discord
            .edit_webhook(&hooks[0].id, Some(&"x".repeat(81)), None, None)
            .await
            .is_err()
    );
    let renamed = discord.webhooks(guild).await.unwrap();
    assert_eq!(
        (renamed[0].name.as_str(), renamed[0].channel.as_str()),
        ("Deploys", fixture.general.as_str())
    );
    // A channel's, as Integrations in its settings lists them.
    let here = discord.channel_webhooks(&fixture.general).await.unwrap();
    assert_eq!(here.len(), 1);
    assert!(discord.channel_webhooks(IDEAS).await.unwrap().is_empty());
    discord.delete_webhook(&hooks[0].id).await.unwrap();
    assert!(discord.webhooks(guild).await.unwrap().is_empty());
    // Bots and Apps: Status Bot, which Bob added, and Remove App.
    let apps = discord.server_apps(guild).await.unwrap();
    assert_eq!(
        (
            apps.len(),
            apps[0].name.as_str(),
            apps[0].added_by.as_deref()
        ),
        (1, "Status Bot", Some("Bob"))
    );
    assert_eq!(apps[0].scopes, ["bot", "applications.commands"]);
    assert_eq!(apps[0].permissions, Some(0), "a bot without a role");
    // Command Permissions: Status Bot's commands, none restricted yet, then
    // /ping denied to @everyone and allowed to a role, and cleared again.
    let app = apps[0].application.clone();
    assert_eq!(app, "1400000000000000007");
    let commands = discord.app_commands(guild, &app).await.unwrap();
    let ping = commands
        .commands
        .iter()
        .find(|command| command.name == "ping")
        .expect("Status Bot's /ping")
        .id
        .clone();
    assert!(commands.overwrites.is_empty());
    assert!(
        commands.roles.iter().all(|(id, ..)| id != guild),
        "no @everyone"
    );
    let admin = commands
        .commands
        .iter()
        .find(|command| command.name == "admin");
    assert_eq!(admin.and_then(|command| command.required), Some(8));
    let rules = vec![
        CommandOverwrite {
            id: guild.to_owned(),
            kind: 1,
            allowed: false,
        },
        CommandOverwrite {
            id: fixture.general.clone(),
            kind: 3,
            allowed: false,
        },
    ];
    discord
        .set_command_permissions(guild, &app, &ping, &rules)
        .await
        .unwrap();
    let set = discord.app_commands(guild, &app).await.unwrap();
    assert_eq!(set.overwrites, [(ping.clone(), rules)]);
    let bad = [CommandOverwrite {
        id: "everyone".into(),
        kind: 1,
        allowed: true,
    }];
    assert!(
        discord
            .set_command_permissions(guild, &app, &ping, &bad)
            .await
            .is_err()
    );
    // The app's own entry holds all its commands'.
    discord
        .set_command_permissions(guild, &app, &app, &[])
        .await
        .unwrap();
    discord
        .set_command_permissions(guild, &app, &ping, &[])
        .await
        .unwrap();
    assert!(
        discord
            .app_commands(guild, &app)
            .await
            .unwrap()
            .overwrites
            .is_empty()
    );
    discord
        .remove_integration(guild, &apps[0].id)
        .await
        .unwrap();
    assert!(discord.server_apps(guild).await.unwrap().is_empty());
    assert!(
        discord
            .remove_integration(guild, &apps[0].id)
            .await
            .is_err()
    );
    // Prune Members: the count, more with a role included, and the prune.
    let roles = discord.roles_page(guild).await.unwrap().roles;
    let count = discord.prune_count(guild, 7, &[]).await.unwrap();
    let every: Vec<String> = roles.iter().map(|role| role.id.clone()).collect();
    let with_roles = discord.prune_count(guild, 7, &every).await.unwrap();
    assert!(with_roles > count, "{count} then {with_roles}");
    assert_eq!(
        discord.prune(guild, 30, &every).await.unwrap(),
        Some(with_roles)
    );
    assert_eq!(discord.prune_count(guild, 7, &every).await.unwrap(), 0);
    assert!(discord.prune_count(guild, 31, &[]).await.is_err());
    post_control(server, "/_control/members-reset", "");
    // A chunk at a time, after the last member of the one before.
    post_control(server, "/_control/members", r#"{"count": 260}"#);
    let (first, total) = search(json!({"or_query": {}, "and_query": {}, "limit": 250})).await;
    assert_eq!((first.len(), total), (250, Some(264)));
    let last = first.last().unwrap();
    let (rest, _) = search(json!({"or_query": {}, "and_query": {}, "limit": 250,
        "after": {"guild_joined_at": last.joined_at, "user_id": last.user.id}}))
    .await;
    assert_eq!(
        names(&rest),
        [
            "member_10",
            "member_9",
            "member_8",
            "member_7",
            "member_6",
            "member_5",
            "member_4",
            "member_3",
            "member_2",
            "member_1",
            "dave",
            "carol",
            "alice",
            "bob"
        ]
    );
    // While Discord indexes the server, it asks to wait.
    post_control(
        server,
        "/_control/members",
        r#"{"indexing": true, "count": 0}"#,
    );
    assert!(matches!(
        discord
            .members_search(guild, &json!({"or_query": {}, "and_query": {}, "limit": 250}))
            .await
            .unwrap(),
        MembersSearch::Indexing(wait) if wait > 0.0
    ));

    // Invites, and revoking one.
    let invites = discord.guild_invites(guild).await.unwrap();
    // A channel's own, as Invites in its settings lists them.
    let general_invites = discord.channel_invites(&fixture.general).await.unwrap();
    assert_eq!(general_invites.len(), invites.len(), "all are to #general");
    let codes: Vec<&str> = invites.iter().map(|invite| invite.code.as_str()).collect();
    assert!(codes.starts_with(&["bobinvite", "carol1"]), "{codes:?}");
    let carols = &invites[1];
    assert_eq!(
        (carols.uses, carols.max_uses, carols.roles.len()),
        (3, 10, 1)
    );
    assert!(carols.expires.is_some() && invites[0].expires.is_none());
    assert_eq!(carols.channel.as_ref().unwrap().1, "general");
    discord.revoke_invite("carol1").await.unwrap();
    assert!(discord.revoke_invite("carol1").await.is_err());
    assert!(
        !discord
            .guild_invites(guild)
            .await
            .unwrap()
            .iter()
            .any(|invite| invite.code == "carol1")
    );

    // Security Actions: invites paused for two hours, then resumed, which
    // GUILD_UPDATE tells.
    let mut live = discord.live();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (invites, dms) = discord
        .pause_server(guild, true, false, 2, (None, None))
        .await
        .unwrap();
    assert!(invites.is_some_and(|until| until.abs_diff(now + 7200) < 60));
    assert_eq!(dms, None);
    live_where(&mut live, |live| match live {
        Live::ServerSettings {
            guild: changed,
            settings,
        } if changed == guild && settings.invites_paused_until == invites => Some(()),
        _ => None,
    })
    .await;
    // DMs paused later leave invites their end.
    let (kept, dms) = discord
        .pause_server(guild, true, true, 6, (invites, None))
        .await
        .unwrap();
    assert_eq!(kept, invites);
    assert!(dms.is_some_and(|until| until.abs_diff(now + 6 * 3600) < 60));
    assert_eq!(
        discord
            .pause_server(guild, false, false, 2, (None, None))
            .await
            .unwrap(),
        (None, None)
    );
    post_control(server, "/_control/guild-reset", "");
}

/// Transfer Ownership and Delete Server, as the server's owner: by the code
/// Discord emails without 2FA, or by confirming with it; part of
/// [`talks_to_the_fake_server`].
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn gives_up_the_server_as_discords_client_does() {
    let fixture = Fixture::start("gives_up_the_server_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    use backcord_discord::mfa::Method;
    let (alice, bob) = ("1400000000000000001", "1400000000000000002");
    let code = |error: anyhow::Error| backcord_discord::api::code(&error);
    let owner = |id: &'static str| {
        move |snapshot: &Snapshot| {
            snapshot
                .servers
                .iter()
                .any(|known| known.id == guild && known.owner_id.as_deref() == Some(id))
        }
    };
    // Bob's, so not hers to give or delete.
    assert_eq!(
        code(discord.delete_guild(guild).await.unwrap_err()),
        Some(50013)
    );
    post_control(
        server,
        "/_control/guild",
        &format!(r#"{{"owner": "{alice}"}}"#),
    );
    snapshot_where(discord, owner(alice)).await;

    // Without 2FA, the code Discord emails gives it away.
    let account = snapshot_where(discord, |snapshot| snapshot.account.is_some()).await;
    assert!(account.account.as_ref().unwrap().has_email);
    assert_eq!(
        code(discord.transfer_guild(guild, bob, None).await.unwrap_err()),
        Some(50035)
    );
    discord.send_guild_pincode(guild).await.unwrap();
    assert!(
        discord
            .transfer_guild(guild, bob, Some("000000"))
            .await
            .is_err()
    );
    discord
        .transfer_guild(guild, bob, Some("424242"))
        .await
        .unwrap();
    snapshot_where(discord, owner(bob)).await;

    // With 2FA, confirming it does; then deleting the server takes it away.
    post_control(
        server,
        "/_control/guild",
        &format!(r#"{{"owner": "{alice}", "alice_mfa": true}}"#),
    );
    snapshot_where(discord, owner(alice)).await;
    let mut live = discord.live();
    let confirm = |id| discord.finish_mfa(id, Method::Totp, "123456");
    let transfer = tokio::spawn({
        let (discord, guild) = (discord.clone(), guild.to_owned());
        async move {
            discord
                .stepping_up(|| discord.transfer_guild(&guild, bob, None))
                .await
        }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    confirm(id).await.unwrap();
    transfer.await.unwrap().unwrap();
    snapshot_where(discord, owner(bob)).await;
    post_control(
        server,
        "/_control/guild",
        &format!(r#"{{"owner": "{alice}"}}"#),
    );
    snapshot_where(discord, owner(alice)).await;
    let delete = tokio::spawn({
        let (discord, guild) = (discord.clone(), guild.to_owned());
        async move { discord.stepping_up(|| discord.delete_guild(&guild)).await }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    confirm(id).await.unwrap();
    delete.await.unwrap().unwrap();
    snapshot_where(discord, |snapshot| {
        !snapshot.servers.iter().any(|known| known.id == guild)
    })
    .await;
    post_control(server, "/_control/rejoin", "");
    snapshot_where(discord, |snapshot| {
        snapshot.servers.iter().any(|known| known.id == guild)
    })
    .await;
    post_control(server, "/_control/guild-reset", "");
    snapshot_where(discord, owner(bob)).await;
}

/// Engagement's Server Widget, Server Template, Enable Community, the
/// Welcome Screen, Onboarding and the Server Guide, as Discord's client
/// uses them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sets_up_community_as_discords_client_does() {
    let fixture = Fixture::start("sets_up_community_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    let general = fixture.general.as_str();
    use serde_json::json;
    let code = |error: anyhow::Error| backcord_discord::api::code(&error);
    // The widget, on with an invite to #general.
    assert_eq!(discord.guild_widget(guild).await.unwrap()["enabled"], false);
    let widget = discord
        .save_guild_widget(guild, true, Some(general))
        .await
        .unwrap();
    assert_eq!(widget, json!({"enabled": true, "channel_id": general}));

    // Server Template: generated, renamed, synced once behind, deleted.
    assert_eq!(discord.guild_templates(guild).await.unwrap(), json!([]));
    discord
        .create_guild_template(guild, "Crew", "Our server")
        .await
        .unwrap();
    assert!(
        discord
            .create_guild_template(guild, "Again", "")
            .await
            .is_err(),
        "one template a server"
    );
    let code_of = |templates: &serde_json::Value| templates[0]["code"].as_str().unwrap().to_owned();
    let template = code_of(&discord.guild_templates(guild).await.unwrap());
    discord
        .edit_guild_template(guild, &template, "Crew 2", "")
        .await
        .unwrap();
    post_control(server, "/_control/template-dirty", "");
    assert_eq!(
        discord.guild_templates(guild).await.unwrap()[0]["is_dirty"],
        true
    );
    discord.sync_guild_template(guild, &template).await.unwrap();
    let synced = discord.guild_templates(guild).await.unwrap();
    assert_eq!(
        (synced[0]["name"].as_str(), synced[0]["is_dirty"].is_null()),
        (Some("Crew 2"), true)
    );
    discord
        .delete_guild_template(guild, &template)
        .await
        .unwrap();
    assert_eq!(discord.guild_templates(guild).await.unwrap(), json!([]));

    // Enable Community takes Administrator, then Discord's requirements;
    // "1" makes the rules channel.
    let enable = json!({"features": ["COMMUNITY"], "verification_level": 1,
        "explicit_content_filter": 2, "rules_channel_id": "1",
        "public_updates_channel_id": general, "default_message_notifications": 1});
    assert_eq!(
        code(
            discord
                .save_guild_settings(guild, &enable)
                .await
                .unwrap_err()
        ),
        Some(50013)
    );
    post_control(
        server,
        "/_control/guild",
        r#"{"owner": "1400000000000000001"}"#,
    );
    snapshot_where(discord, |snapshot| {
        snapshot.servers.iter().any(|known| {
            known.id == guild && known.owner_id.as_deref() == Some("1400000000000000001")
        })
    })
    .await;
    assert_eq!(
        code(
            discord
                .save_guild_settings(guild, &json!({"features": ["COMMUNITY"]}))
                .await
                .unwrap_err()
        ),
        Some(50035),
        "safety settings and channels first"
    );
    discord.remove_risky_permissions(guild).await.unwrap();
    let settings = discord.save_guild_settings(guild, &enable).await.unwrap();
    assert!(settings.features.iter().any(|f| f == "COMMUNITY"));
    let rules = settings.rules_channel.clone().unwrap();
    assert_ne!(rules, general, "a new channel");
    assert_eq!(settings.updates_channel.as_deref(), Some(general));
    let settings = discord
        .save_guild_settings(guild, &json!({"preferred_locale": "it"}))
        .await
        .unwrap();
    assert_eq!(settings.locale, "it");

    // The Welcome Screen, turned on with #general recommended.
    let screen = discord
        .save_welcome_screen(
            guild,
            &json!({"enabled": true, "description": "Hi",
                "welcome_channels": [{"channel_id": general, "description": "Chat here",
                    "emoji_id": null, "emoji_name": "💬"}]}),
        )
        .await
        .unwrap();
    assert_eq!(screen["welcome_channels"][0]["description"], "Chat here");
    let settings = discord.guild_settings(guild).await.unwrap();
    assert!(
        settings
            .features
            .iter()
            .any(|f| f == "WELCOME_SCREEN_ENABLED")
    );

    // Onboarding: on only with a default channel; a question's answers
    // come back with their emoji as objects.
    let question = json!({"id": "1", "type": 0, "title": "Pick", "single_select": false,
        "required": false, "in_onboarding": true, "options": [{"id": "2", "title": "Games",
        "description": "", "channel_ids": [general], "role_ids": [], "emoji_id": null,
        "emoji_name": "🎮", "emoji_animated": false}]});
    assert!(
        discord
            .save_onboarding(
                guild,
                &json!({"prompts": [], "default_channel_ids": [], "enabled": true, "mode": 0})
            )
            .await
            .is_err()
    );
    let saved = discord
        .save_onboarding(
            guild,
            &json!({"prompts": [question], "default_channel_ids": [general], "enabled": true, "mode": 0}),
        )
        .await
        .unwrap();
    assert_eq!(saved["prompts"][0]["options"][0]["emoji"]["name"], "🎮");
    let setup = discord.onboarding_setup(guild).await.unwrap();
    assert_eq!(setup["default_channel_ids"], json!([general]));
    assert_eq!(setup["enabled"], true);

    // The Server Guide: none, then Bob's.
    let (guide, _) = discord.server_guide(guild).await.unwrap();
    assert!(guide.is_null());
    post_control(server, "/_control/server-guide", "");
    let (guide, progress) = discord.server_guide(guild).await.unwrap();
    assert_eq!(guide["new_member_actions"][0]["title"], "Say hello");
    assert!(progress["channel_actions"].is_object());
    // A task done is so the next time; one it hasn't is refused.
    discord.complete_guide_task(guild, general).await.unwrap();
    assert!(discord.complete_guide_task(guild, "1").await.is_err());
    let (_, progress) = discord.server_guide(guild).await.unwrap();
    assert_eq!(progress["channel_actions"][general]["completed"], true);
    discord.withdraw_join_request(guild).await.unwrap();

    // Disable Community.
    let settings = discord
        .save_guild_settings(guild, &json!({"features": ["WELCOME_SCREEN_ENABLED"]}))
        .await
        .unwrap();
    assert!(!settings.features.iter().any(|f| f == "COMMUNITY"));
    post_control(server, "/_control/guild-reset", "");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn keeps_this_accounts_nickname_when_someone_else_changes_it() {
    /// Anti Nickname Change, off again however the test ends.
    struct On;
    impl Drop for On {
        fn drop(&mut self) {
            backcord_discord::service::set_keep_nickname(false);
        }
    }
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        ..
    } = Fixture::start("keeps_this_accounts_nickname_when_someone_else_changes_it").await;
    let me = snapshot.user_id.clone().unwrap();
    let named = |nick: &str| {
        let discord = &discord;
        let (guild, me) = (guild.clone(), me.clone());
        let nick = nick.to_owned();
        move || discord.name(&guild, &me).as_deref() == Some(nick.as_str())
    };
    // Off, Bob's rename stays.
    discord.set_member_nick(&guild, &me, "Ally").await.unwrap();
    until("she is Ally", named("Ally")).await;
    post_control(server, "/_control/rename-alice", "Clown");
    until("Bob renamed her", named("Clown")).await;

    // On, her own change stays, and Bob's goes back to it.
    let _on = On;
    backcord_discord::service::set_keep_nickname(true);
    discord.set_member_nick(&guild, &me, "Ally").await.unwrap();
    until("she is Ally again", named("Ally")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(named("Ally")(), "her own change stays");
    // Bob's rename lasts only until BACKCORD sets hers back, which may be
    // sooner than a look at her name: what Discord holds tells it did.
    let held = || control(server, "GET", "/_control/alice-nick", "");
    post_control(server, "/_control/rename-alice", "Clown");
    until("her nickname came back", || {
        held() == "Ally" && named("Ally")()
    })
    .await;
    // Taken away, it comes back too.
    post_control(server, "/_control/rename-alice", "");
    until("her nickname came back again", || {
        held() == "Ally" && named("Ally")()
    })
    .await;
}

/// AutoMod in Server Settings, as Discord's client uses it: the rules
/// listed, one made, switched off and changed, Discord's limits and form
/// errors, and one deleted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn manages_automod_rules() {
    use serde_json::json;
    let fixture = Fixture::start("manages_automod_rules").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    // Bob's rule from before, on Discord's profanity list.
    let rules = discord.automod_rules(guild).await.unwrap();
    let rules = rules.as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["trigger_type"], 4);
    assert_eq!(rules[0]["trigger_metadata"]["presets"], json!([1]));

    // A keyword rule, as AutoMod's form sends it.
    let made = discord
        .create_automod_rule(
            guild,
            &json!({
                "name": "No spoilers", "event_type": 1, "trigger_type": 1, "enabled": true,
                "trigger_metadata": {"keyword_filter": ["spoiler"], "regex_patterns": ["end(ing)?"],
                                     "allow_list": []},
                "actions": [{"type": 1, "metadata": {"custom_message": "Not here."}},
                            {"type": 3, "metadata": {"duration_seconds": 60}}],
                "exempt_roles": [], "exempt_channels": [],
            }),
        )
        .await
        .unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    assert_eq!(made["creator_id"], "1400000000000000001");
    assert_eq!(made["actions"][1]["metadata"]["duration_seconds"], 60);

    // Its switch, then a change; the trigger type stays.
    let off = discord
        .edit_automod_rule(guild, &id, &json!({"enabled": false}))
        .await
        .unwrap();
    assert_eq!(
        (off["enabled"].clone(), off["name"].clone()),
        (json!(false), json!("No spoilers"))
    );
    let changed = discord
        .edit_automod_rule(
            guild,
            &id,
            &json!({"name": "Spoilers", "trigger_type": 5,
                    "trigger_metadata": {"keyword_filter": ["spoiler", "leak"]}}),
        )
        .await
        .unwrap();
    assert_eq!(changed["trigger_type"], 1);
    assert_eq!(
        changed["trigger_metadata"]["keyword_filter"],
        json!(["spoiler", "leak"])
    );

    // The roles and channels it leaves alone, which Discord keeps to 20
    // roles and 50 channels.
    let exempt = discord
        .edit_automod_rule(
            guild,
            &id,
            &json!({"exempt_roles": ["20"], "exempt_channels": ["30", "31"]}),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            exempt["exempt_roles"].clone(),
            exempt["exempt_channels"].clone()
        ),
        (json!(["20"]), json!(["30", "31"]))
    );
    let roles: Vec<String> = (0..21).map(|role| role.to_string()).collect();
    let refused = discord
        .edit_automod_rule(guild, &id, &json!({"exempt_roles": roles}))
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Exempt roles: Must be 20 or fewer in length."
    );

    // Discord's refusals, in words: a regex that doesn't compile, a timeout
    // for a member's profile, and a second rule of a kind that takes one.
    let refused = discord
        .edit_automod_rule(
            guild,
            &id,
            &json!({"trigger_metadata": {"regex_patterns": ["(unclosed"]}}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.to_string(), "Regex patterns: Invalid regex");
    let refused = discord
        .create_automod_rule(
            guild,
            &json!({"name": "Names", "event_type": 2, "trigger_type": 6,
                    "trigger_metadata": {"keyword_filter": ["admin"]},
                    "actions": [{"type": 3, "metadata": {"duration_seconds": 60}}]}),
        )
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Type: This action isn't allowed for this trigger type."
    );
    let refused = discord
        .create_automod_rule(
            guild,
            &json!({"name": "Lists", "event_type": 1, "trigger_type": 4,
                    "trigger_metadata": {"presets": [2]}, "actions": [{"type": 1, "metadata": {}}]}),
        )
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Trigger type: Maximum number of rules of this type reached"
    );

    // Delete, after which Discord no longer has it.
    discord.delete_automod_rule(guild, &id).await.unwrap();
    assert!(discord.delete_automod_rule(guild, &id).await.is_err());
    assert_eq!(
        discord
            .automod_rules(guild)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let sent: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/automod", "")).unwrap();
    let methods: Vec<&str> = sent
        .as_array()
        .unwrap()
        .iter()
        .map(|sent| sent["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        [
            "POST", "PATCH", "PATCH", "PATCH", "PATCH", "PATCH", "POST", "POST", "DELETE"
        ],
        "what Discord doesn't have isn't recorded"
    );
}

/// The first snapshot that passes `check` while online, through being
/// disconnected and connecting again.
async fn online_where(discord: &Discord, check: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
    let mut snapshots = discord.snapshots();
    timeout(WAIT, async {
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            if snapshot.status == Status::Online && check(&snapshot) {
                return snapshot;
            }
            snapshots.changed().await.unwrap();
        }
    })
    .await
    .expect("timed out waiting for a snapshot")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_second_connect_gets_only_what_changed() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("a_second_connect_gets_only_what_changed").await;
    let kinds = || -> serde_json::Value {
        serde_json::from_str(&control(server, "GET", "/_control/ready-kinds", "")).unwrap()
    };
    let first = kinds();
    assert_eq!(
        first[0]["guilds"][&guild], "full",
        "the first READY has it all"
    );
    let ours = |snapshot: &Snapshot| {
        snapshot
            .servers
            .iter()
            .find(|known| known.id == guild)
            .cloned()
            .unwrap()
    };
    // #general read, so that what Bob posts while Alice is away is unread.
    discord.mark_read(&guild, &general, true);
    let read = snapshot_where(&discord, |snapshot| {
        !ours(snapshot).channel(&general).unwrap().marks.unread
    })
    .await;
    let last_read = ours(&read).channel(&general).unwrap().marks.last_read;
    until("the read reaches Discord", || {
        control(server, "GET", "/_control/acks", "").contains(&general)
    })
    .await;

    // Discord ends the session and "Server" changes before Alice is back:
    // #ideas renamed, Create Room deleted, a role made, a message posted.
    post_control(server, "/_control/offline-changes", "");
    let back = online_where(&discord, |snapshot| {
        ours(snapshot)
            .text_channels()
            .any(|channel| channel.name == "ideas-renamed")
    })
    .await;
    let kinds = kinds();
    assert_eq!(kinds.as_array().unwrap().len(), 2);
    assert_eq!(kinds[1]["guilds"][&guild], "partial");
    assert_eq!(kinds[1]["read_state"], "partial");
    assert_eq!(kinds[1]["user_guild_settings"], "partial");
    assert!(
        kinds[1]["bytes"].as_u64() < kinds[0]["bytes"].as_u64(),
        "{kinds}"
    );
    let shown = ours(&back);
    assert!(
        !shown
            .voice_channels()
            .any(|channel| channel.name == "Create Room")
    );
    assert!(
        shown
            .voice_channels()
            .any(|channel| channel.name == "Lounge")
    );
    assert!(shown.role_names.values().any(|name| name == "Night shift"));
    assert!(shown.role_names.values().any(|name| name == "Mods"), "kept");
    assert!(!shown.emojis.is_empty(), "kept");
    let marks = shown.channel(&general).unwrap().marks;
    assert!(marks.unread, "the message posted while away");
    assert_eq!(marks.last_read, last_read, "the read state kept");
    assert!(shown.marks.roles.len() == ours(&read).marks.roles.len());

    // Deleted while away, where Discord can't say what went: BACKCORD asks
    // which channels exist, and the deleted one goes.
    let ideas = shown
        .text_channels()
        .find(|channel| channel.name == "ideas-renamed")
        .unwrap()
        .id
        .clone();
    post_control(server, "/_control/offline-delete?unsynced", &ideas);
    online_where(&discord, |snapshot| {
        ours(snapshot).channel(&ideas).is_none()
    })
    .await;
    let kinds = self::kinds_of(server);
    assert_eq!(kinds[2]["guilds"][&guild], "partial");
}

fn kinds_of(server: &str) -> serde_json::Value {
    serde_json::from_str(&control(server, "GET", "/_control/ready-kinds", "")).unwrap()
}
