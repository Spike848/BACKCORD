//! A Discord channel's settings: Overview, and Permissions' overwrites.

use super::*;
use crate::chat::{ChannelKind, ChannelOverwrite, OverwriteChange, RoleMember};
use backcord_discord::ready::permission;

const NEWS: &str = "discord:10:12";

fn input(app: &mut Application, input: ChannelInput) -> Vec<Effect> {
    app.dispatch(Action::ChannelSettings(input))
}

fn screen(app: &Application) -> &ChannelSettingsScreen {
    app.state.channel_settings.as_ref().unwrap()
}

fn overwrite(id: &str, allow: u64, deny: u64) -> ChannelOverwrite {
    ChannelOverwrite {
        id: id.into(),
        member: false,
        allow,
        deny,
    }
}

/// The overwrite change sent, if one was.
fn change(effects: &[Effect]) -> Option<&OverwriteChange> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::ChangeOverwrites { room, change }))]
            if room == NEWS =>
        {
            Some(change)
        }
        _ => None,
    }
}

fn bit(flag: u64) -> u32 {
    flag.trailing_zeros()
}

/// #news's settings, for one who may manage the channel and its webhooks.
fn managed() -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let roles = Arc::make_mut(&mut server.roles);
        *roles.get_mut("20").unwrap() |= permission::MANAGE_CHANNELS | permission::MANAGE_WEBHOOKS;
    });
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    app
}

fn hook(id: &str) -> crate::chat::Webhook {
    crate::chat::Webhook {
        id: id.into(),
        name: format!("Hook {id}"),
        channel: "12".into(),
        kind: 1,
        ..Default::default()
    }
}

#[test]
fn a_list_discord_didnt_send_isnt_an_empty_one_and_is_asked_for_again() {
    let mut app = managed();
    input(&mut app, ChannelInput::Section(ChannelSection::Invites));
    // Overview's failure, come late, isn't this page's.
    app.apply(Event::ChannelLoaded {
        room: NEWS.into(),
        result: Err("late".into()),
    });
    assert!(screen(&app).error.is_none());
    app.apply(Event::ChannelInvitesLoaded {
        room: NEWS.into(),
        result: Err("Discord is busy".into()),
    });
    assert!(screen(&app).invites.is_none() && screen(&app).unsent());
    assert_eq!(screen(&app).error.as_deref(), Some("Discord is busy"));
    let again = input(&mut app, ChannelInput::Section(ChannelSection::Invites));
    assert_eq!(again.len(), 1, "Try Again asks again");
    assert!(screen(&app).error.is_none());

    input(
        &mut app,
        ChannelInput::Section(ChannelSection::Integrations),
    );
    app.apply(Event::ChannelWebhooksLoaded {
        room: NEWS.into(),
        result: Err("Discord is busy".into()),
    });
    assert!(screen(&app).webhooks.is_none() && screen(&app).error.is_some());
    let again = input(
        &mut app,
        ChannelInput::Section(ChannelSection::Integrations),
    );
    assert_eq!(again.len(), 1);
    // The connection goes while it loads: it says so instead of waiting on.
    app.state.channel_settings.as_mut().unwrap().stopped();
    assert!(screen(&app).unsent() && screen(&app).error.is_some());
}

/// Discord revoked it but didn't list the invites again: it goes all the
/// same, and the page says what didn't come.
#[test]
fn a_revoked_invite_goes_from_the_channels_list_without_a_new_one() {
    let invite = |code: &str| crate::chat::ServerInvite {
        code: code.into(),
        inviter: None,
        channel: "#news".into(),
        uses: 0,
        max_uses: 0,
        expires: None,
        roles: vec![],
        bypass: false,
    };
    let mut app = managed();
    input(&mut app, ChannelInput::Section(ChannelSection::Invites));
    app.apply(Event::ChannelInvitesLoaded {
        room: NEWS.into(),
        result: Ok(vec![invite("abc"), invite("def")]),
    });
    app.apply(Event::InviteRevoked {
        server: "discord:10".into(),
        code: "abc".into(),
        result: Ok(()),
    });
    app.apply(Event::ChannelInvitesLoaded {
        room: NEWS.into(),
        result: Err("Discord is busy".into()),
    });
    let codes: Vec<&str> = screen(&app)
        .invites
        .iter()
        .flatten()
        .map(|invite| invite.code.as_str())
        .collect();
    assert_eq!(codes, ["def"]);
}

#[test]
fn a_channels_webhooks_open_closed_and_hold_back_a_changed_one_once() {
    let mut app = managed();
    let webhook = |app: &mut Application, done| input(app, ChannelInput::Webhook(done));
    input(
        &mut app,
        ChannelInput::Section(ChannelSection::Integrations),
    );
    app.apply(Event::ChannelWebhooksLoaded {
        room: NEWS.into(),
        result: Ok(vec![hook("1"), hook("2")]),
    });
    let page = |app: &Application| screen(app).webhooks.clone().expect("its webhooks");
    assert!(page(&app).open.is_none(), "none opens by itself");
    webhook(&mut app, WebhookInput::Open("1".into()));
    webhook(&mut app, WebhookInput::Name("Deploys".into()));
    // Another webhook, then another page: each waits once, saying why.
    webhook(&mut app, WebhookInput::Open("2".into()));
    assert!(page(&app).error.is_some());
    assert_eq!(page(&app).open.expect("still open").name, "Deploys");
    webhook(&mut app, WebhookInput::Name("Deploys!".into()));
    assert!(page(&app).error.is_none(), "written on: asked again later");
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    assert_eq!(screen(&app).section, ChannelSection::Integrations);
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    assert_eq!(screen(&app).section, ChannelSection::Permissions);
}

/// Delete Channel closed the settings over a webhook's draft, unasked.
#[test]
fn delete_channel_holds_back_a_changed_webhook_once() {
    let mut app = managed();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_WEBHOOKS;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(app.may_delete_channel(NEWS));
    input(
        &mut app,
        ChannelInput::Section(ChannelSection::Integrations),
    );
    app.apply(Event::ChannelWebhooksLoaded {
        room: NEWS.into(),
        result: Ok(vec![hook("1")]),
    });
    input(
        &mut app,
        ChannelInput::Webhook(WebhookInput::Open("1".into())),
    );
    input(
        &mut app,
        ChannelInput::Webhook(WebhookInput::Name("Deploys".into())),
    );
    input(&mut app, ChannelInput::Delete);
    let page = screen(&app).webhooks.clone().expect("still open");
    assert!(page.error.is_some());
    input(&mut app, ChannelInput::Delete);
    assert!(app.state.channel_settings.is_none());
}

/// What a notification's click asks before it closes them: a draft holds
/// them however often it's asked, and says so.
#[test]
fn channel_settings_hold_what_isnt_saved_however_often_a_notification_asks() {
    let hold = |app: &mut Application| {
        let screen = app.state.channel_settings.as_mut().unwrap();
        screen.hold_unsaved()
    };
    let mut app = managed();
    assert!(!hold(&mut app), "nothing written");
    input(
        &mut app,
        ChannelInput::Section(ChannelSection::Integrations),
    );
    app.apply(Event::ChannelWebhooksLoaded {
        room: NEWS.into(),
        result: Ok(vec![hook("1")]),
    });
    for done in [
        WebhookInput::Open("1".into()),
        WebhookInput::Name("Deploys".into()),
    ] {
        input(&mut app, ChannelInput::Webhook(done));
    }
    for _ in 0..3 {
        assert!(hold(&mut app));
        assert!(screen(&app).webhooks.as_ref().unwrap().error.is_some());
    }

    let mut app = managed();
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    let send = bit(permission::SEND_MESSAGES);
    input(&mut app, ChannelInput::Set(send, OverwriteState::Neutral));
    for asked in 1..=4 {
        assert!(hold(&mut app));
        assert_eq!((screen(&app).nudge, screen(&app).refused), (asked, 0));
    }
}

#[test]
fn channel_settings_close_on_the_third_try_with_changes() {
    let mut app = managed();
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    let send = bit(permission::SEND_MESSAGES);
    input(&mut app, ChannelInput::Set(send, OverwriteState::Neutral));
    for tries in 1..=LEAVE_TRIES {
        input(&mut app, ChannelInput::Close);
        assert_eq!(screen(&app).refused, tries);
    }
    // Anything else done here starts the count again.
    input(&mut app, ChannelInput::Select("10".into()));
    assert_eq!(screen(&app).refused, 0);
    for _ in 0..LEAVE_TRIES {
        input(&mut app, ChannelInput::Close);
    }
    input(&mut app, ChannelInput::Close);
    assert!(app.state.channel_settings.is_none());
}

#[test]
fn manage_roles_alone_opens_a_channels_permissions_and_not_its_overview() {
    let mut app = discord_server();
    assert!(app.menu_choices(NEWS).contains(&MenuChoice::EditChannel));
    assert!(
        app.dispatch(Action::OpenChannelSettings(NEWS.into()))
            .is_empty(),
        "nothing to load without Overview"
    );
    assert_eq!(app.channel_sections(NEWS), [ChannelSection::Permissions]);
    assert_eq!(screen(&app).section, ChannelSection::Permissions);
    assert!(input(&mut app, ChannelInput::Section(ChannelSection::Overview)).is_empty());
    assert_eq!(screen(&app).section, ChannelSection::Permissions);
    // @everyone's, as the channel has it.
    assert_eq!(
        app.listed_overwrites(),
        [overwrite("10", 0, permission::SEND_MESSAGES)]
    );
    assert!(!app.synced(NEWS), "the category has none");
}

#[test]
fn permissions_change_as_discords_client_lets_them_and_save_one_at_a_time() {
    let mut app = discord_server();
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    let rules = app.overwrite_rules(NEWS);
    assert!(!rules.all && !rules.granted);
    assert!(
        rules.locked(bit(permission::MANAGE_MESSAGES))
            && rules.locked(bit(permission::MANAGE_ROLES)),
        "none of her roles have it; Manage Permissions takes the channel's own"
    );

    // Allowing what she has; what she lacks stays as it is.
    input(
        &mut app,
        ChannelInput::Set(bit(permission::SEND_MESSAGES), OverwriteState::Allow),
    );
    input(
        &mut app,
        ChannelInput::Set(bit(permission::MANAGE_MESSAGES), OverwriteState::Deny),
    );
    let everyone = overwrite("10", permission::SEND_MESSAGES, 0);
    assert_eq!(
        screen(&app).permissions.edits,
        std::slice::from_ref(&everyone)
    );

    // Denying View Channel to @everyone would deny it to her too.
    input(
        &mut app,
        ChannelInput::Set(bit(permission::VIEW_CHANNEL), OverwriteState::Deny),
    );
    assert_eq!(
        screen(&app).permissions.confirm,
        Some(OverwriteConfirm::DenySelf("@everyone".into()))
    );
    input(&mut app, ChannelInput::Cancel);
    assert_eq!(
        screen(&app).permissions.edits,
        std::slice::from_ref(&everyone)
    );

    // Leaving waits for the bar; saving sends the changed one.
    assert!(input(&mut app, ChannelInput::Close).is_empty());
    assert_eq!(screen(&app).nudge, 1);
    let saving = input(&mut app, ChannelInput::Save);
    assert_eq!(
        change(&saving),
        Some(&OverwriteChange::Put(vec![everyone.clone()]))
    );
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Ok(()),
    });
    assert!(!screen(&app).changed() && !screen(&app).saving);
    assert_eq!(app.listed_overwrites(), std::slice::from_ref(&everyone));

    // A snapshot from before Discord's CHANNEL_UPDATE doesn't undo it; one
    // with a change made elsewhere does show.
    change_marks(&mut app, |_, marks| marks.roles = vec!["20".into()]);
    assert_eq!(app.listed_overwrites(), [everyone]);
    change_server(&mut app, |server| {
        server.put_channel(&serde_json::json!({
            "id": "12", "type": 0, "name": "news", "position": 1, "parent_id": "4",
            "permission_overwrites": [{"id": "10", "type": 0, "allow": "0", "deny": "0"}],
        }));
    });
    assert_eq!(app.listed_overwrites(), [overwrite("10", 0, 0)]);
}

#[test]
fn roles_and_members_are_added_and_removed_at_once() {
    let mut app = discord_server();
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    assert!(
        input(&mut app, ChannelInput::Add("30".into(), None)).is_empty(),
        "only from the picker"
    );
    input(&mut app, ChannelInput::Adding(true));
    let adding = input(&mut app, ChannelInput::Add("30".into(), None));
    assert_eq!(
        change(&adding),
        Some(&OverwriteChange::Put(vec![overwrite("30", 0, 0)]))
    );
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Ok(()),
    });
    assert_eq!(screen(&app).permissions.selected, "30");
    let listed = app.listed_overwrites();
    let names: Vec<String> = listed
        .iter()
        .map(|known| app.overwrite_name(NEWS, known))
        .collect();
    assert_eq!(names, ["@everyone", "Helpers"]);

    // A member, named as the picker found her. A search Discord refuses
    // says so, until something else is typed.
    input(&mut app, ChannelInput::Adding(true));
    input(&mut app, ChannelInput::FindMembers("er".into()));
    app.apply(Event::RoleFindFailed {
        server: "discord:10".into(),
        query: "er".into(),
        why: "no".into(),
    });
    let failed = |app: &Application| {
        let adding = screen(app).permissions.adding.as_ref().unwrap();
        adding.failed.clone()
    };
    assert_eq!(failed(&app).as_deref(), Some("no"));
    input(&mut app, ChannelInput::FindMembers("eri".into()));
    assert_eq!(failed(&app), None);
    let found = RoleMember {
        id: "5".into(),
        name: "Erin".into(),
        username: Some("erin".into()),
        avatar: String::new(),
    };
    input(&mut app, ChannelInput::Add("5".into(), Some(found)));
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Ok(()),
    });
    let listed = app.listed_overwrites();
    assert_eq!(app.overwrite_name(NEWS, &listed[2]), "Erin");

    // Removing asks first, and @everyone's isn't removed.
    input(&mut app, ChannelInput::Select("10".into()));
    input(&mut app, ChannelInput::Remove);
    assert!(screen(&app).permissions.confirm.is_none());
    input(&mut app, ChannelInput::Select("30".into()));
    input(&mut app, ChannelInput::Remove);
    assert_eq!(
        change(&input(&mut app, ChannelInput::Confirm)),
        Some(&OverwriteChange::Delete("30".into()))
    );
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Err("no".into()),
    });
    assert_eq!(screen(&app).error.as_deref(), Some("no"));
    assert_eq!(app.listed_overwrites().len(), 3, "a refusal keeps it");
}

#[test]
fn private_and_sync_work_as_discords_do() {
    let mut app = discord_server();
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    let view = permission::VIEW_CHANNEL;
    input(&mut app, ChannelInput::Private(true));
    let page = &screen(&app).permissions;
    assert!(page.private(view));
    assert_eq!(
        page.draft(),
        [
            overwrite("10", 0, permission::SEND_MESSAGES | view),
            ChannelOverwrite {
                id: "1".into(),
                member: true,
                allow: view,
                deny: 0,
            }
        ],
        "she keeps it herself"
    );
    // Hers goes first: once @everyone can't see it, she couldn't change
    // anything more in it.
    let order = |effects: &[Effect]| match change(effects) {
        Some(OverwriteChange::Put(put)) => put.iter().map(|known| known.id.clone()).collect(),
        _ => vec![],
    };
    assert_eq!(order(&input(&mut app, ChannelInput::Save)), ["1", "10"]);
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Err("no".into()),
    });

    // Syncing waits for the draft, then takes the category's.
    input(&mut app, ChannelInput::Sync);
    assert!(change(&input(&mut app, ChannelInput::Confirm)).is_none());
    assert_eq!(screen(&app).nudge, 1);
    input(&mut app, ChannelInput::Undo);
    input(&mut app, ChannelInput::Sync);
    assert_eq!(
        change(&input(&mut app, ChannelInput::Confirm)),
        Some(&OverwriteChange::Sync(vec![overwrite("10", 0, 0)]))
    );

    // A channel whose category went asks for nothing.
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Err("no".into()),
    });
    input(&mut app, ChannelInput::Sync);
    assert!(screen(&app).permissions.confirm.is_some());
    change_server(&mut app, |server| server.categories = Arc::default());
    assert!(change(&input(&mut app, ChannelInput::Confirm)).is_none());
}

#[test]
fn an_overview_discord_didnt_send_is_asked_for_again() {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    let asks = |effects: Vec<Effect>| {
        matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::ChannelSettings { room }
            ))] if room == NEWS
        )
    };
    let overview = || ChannelInput::Section(ChannelSection::Overview);
    assert!(input(&mut app, overview()).is_empty(), "on its way");
    let refuse = |app: &mut Application| {
        app.apply(Event::ChannelLoaded {
            room: NEWS.into(),
            result: Err("no".into()),
        });
    };
    refuse(&mut app);
    assert!(asks(input(&mut app, overview())), "Try Again");
    assert!(screen(&app).error.is_none());
    refuse(&mut app);
    // Another page puts the error away; coming back asks again.
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    assert!(asks(input(&mut app, overview())));
}

#[test]
fn a_channel_with_overview_loads_it_and_closes_once_nothing_is_hers_to_change() {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(matches!(
        app.dispatch(Action::OpenChannelSettings(NEWS.into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ChannelSettings { room }))] if room == NEWS
    ));
    assert_eq!(screen(&app).section, ChannelSection::Overview);
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": "0"}),
        );
    });
    assert!(app.state.channel_settings.is_none());
}

#[test]
fn a_voice_channels_overview_sets_its_limit_bitrate_region_and_video_quality() {
    use crate::chat::{ChannelSettings, VoiceRegion};
    const LOUNGE: &str = "discord:10:14";
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(matches!(
        app.dispatch(Action::OpenChannelSettings(LOUNGE.into())).as_slice(),
        [
            Effect::Backend(Command::Discord(DiscordCommand::ChannelSettings { room })),
            Effect::Backend(Command::Discord(DiscordCommand::VoiceRegions { server })),
        ] if room == LOUNGE && server == "discord:10"
    ));
    assert!(screen(&app).voice);
    let loaded = ChannelSettings {
        name: "Lounge".into(),
        bitrate: 64_000,
        video_quality: 1,
        ..Default::default()
    };
    app.apply(Event::ChannelLoaded {
        room: LOUNGE.into(),
        result: Ok(loaded.clone()),
    });
    app.apply(Event::VoiceRegions {
        server: "discord:10".into(),
        regions: vec![VoiceRegion {
            id: "milan".into(),
            name: "Milan".into(),
        }],
    });
    assert_eq!(screen(&app).regions.len(), 1);
    input(&mut app, ChannelInput::Bitrate(200_000));
    input(&mut app, ChannelInput::UserLimit(150));
    input(&mut app, ChannelInput::Region(Some("mars".into())));
    input(&mut app, ChannelInput::VideoQuality(3));
    let draft = screen(&app).overview.clone().unwrap().1;
    assert_eq!(
        (
            draft.bitrate,
            draft.user_limit,
            draft.region,
            draft.video_quality
        ),
        (96_000, 99, None, 1),
        "within level 0's bitrate, 99 people, the regions offered and Discord's modes"
    );
    input(&mut app, ChannelInput::Region(Some("milan".into())));
    input(&mut app, ChannelInput::VideoQuality(2));
    input(&mut app, ChannelInput::Announcement(true));
    assert!(matches!(
        input(&mut app, ChannelInput::Save).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::EditChannel {
            room, kind: ChannelKind::Voice, was, settings
        }))] if room == LOUNGE && **was == loaded && settings.region.as_deref() == Some("milan")
            && settings.video_quality == 2 && settings.user_limit == 99 && settings.announcement.is_none()
    ));
    // While the save is on its way the draft holds still: what lands as
    // saved is what was sent.
    assert!(screen(&app).saving);
    input(&mut app, ChannelInput::UserLimit(20));
    input(&mut app, ChannelInput::Bitrate(80_000));
    let draft = screen(&app).overview.clone().unwrap().1;
    assert_eq!((draft.user_limit, draft.bitrate), (99, 96_000));
    // The backend starting again answers nothing: the draft waits, and the
    // settings can close, as they can't while a save is on its way.
    app.apply(Event::Restarting("Tries again in 2 s.".into()));
    assert!(!screen(&app).saving && screen(&app).changed());
    assert!(screen(&app).error.is_some());
    input(&mut app, ChannelInput::Undo);
    input(&mut app, ChannelInput::Close);
    assert!(app.state.channel_settings.is_none());
}

#[test]
fn announcement_channel_turns_on_only_in_a_community_server() {
    use crate::chat::ChannelSettings;
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    assert!(!screen(&app).voice);
    let loaded = ChannelSettings {
        name: "news".into(),
        announcement: Some(false),
        ..Default::default()
    };
    app.apply(Event::ChannelLoaded {
        room: NEWS.into(),
        result: Ok(loaded),
    });
    assert!(!app.may_announce(NEWS));
    input(&mut app, ChannelInput::Announcement(true));
    assert!(!screen(&app).changed());
    change_server(&mut app, |server| server.community = true);
    assert!(app.may_announce(NEWS));
    input(&mut app, ChannelInput::Announcement(true));
    assert!(matches!(
        input(&mut app, ChannelInput::Save).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::EditChannel { settings, .. }))]
            if settings.announcement == Some(true)
    ));
}

#[test]
fn a_forums_overview_changes_what_its_posts_start_with() {
    use crate::chat::{ChannelSettings, ForumDefaults};
    let mut app = discord_server();
    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    app.apply(Event::ChannelLoaded {
        room: NEWS.into(),
        result: Ok(ChannelSettings {
            name: "news".into(),
            flags: SPOILER_CHANNEL,
            forum: Some(ForumDefaults::default()),
            ..Default::default()
        }),
    });
    // Its Post Guidelines may be longer than another channel's topic.
    input(&mut app, ChannelInput::Topic("x".repeat(4096)));
    assert!(screen(&app).ready());
    input(&mut app, ChannelInput::Topic("x".repeat(4097)));
    assert!(screen(&app).problem().is_some() && !screen(&app).ready());
    input(&mut app, ChannelInput::Topic(String::new()));
    input(&mut app, ChannelInput::PostReaction(Some("👍".into())));
    input(&mut app, ChannelInput::PostSort(ForumSort::Creation));
    input(&mut app, ChannelInput::PostGallery(true));
    input(&mut app, ChannelInput::PostSlowmode(30));
    input(&mut app, ChannelInput::PostSlowmode(31));
    input(&mut app, ChannelInput::RequireTag(true));
    let sent = match input(&mut app, ChannelInput::Save).as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::EditChannel { settings, .. }))] => {
            settings.clone()
        }
        _ => panic!("the forum's settings go to Discord"),
    };
    assert_eq!(sent.flags, SPOILER_CHANNEL | REQUIRE_TAG);
    let forum = sent.forum.expect("a forum's");
    assert!(forum.by_creation && forum.gallery);
    assert_eq!(forum.post_slowmode, 30, "Discord's steps alone");
    let reaction = forum.reaction.expect("the reaction");
    assert_eq!((reaction.id, reaction.name.as_str()), (None, "👍"));
}

#[test]
fn delete_channel_closes_the_settings_and_asks_once_nothing_is_unsaved() {
    let mut app = discord_server();
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    assert!(!app.may_delete_channel(NEWS), "Manage Roles alone");
    input(&mut app, ChannelInput::Delete);
    assert!(app.state.channel_settings.is_some());

    change_server(&mut app, |server| {
        let bits = permission::MANAGE_CHANNELS | permission::MANAGE_ROLES;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    assert!(app.may_delete_channel(NEWS));
    input(&mut app, ChannelInput::Section(ChannelSection::Permissions));
    input(&mut app, ChannelInput::Private(true));
    input(&mut app, ChannelInput::Delete);
    assert_eq!(screen(&app).nudge, 1, "the draft first");
    input(&mut app, ChannelInput::Undo);
    input(&mut app, ChannelInput::Delete);
    assert!(app.state.channel_settings.is_none());
    assert!(matches!(
        app.state.channel_dialog.as_ref().map(|dialog| &dialog.ask),
        Some(ChannelAsk::Delete(room)) if room == NEWS
    ));
}

#[test]
fn a_draft_waits_while_discord_reconnects() {
    let mut app = discord_server();
    app.dispatch(Action::OpenChannelSettings(NEWS.into()));
    input(&mut app, ChannelInput::Private(true));
    let snapshot = |app: &Application, status| {
        discord_event(backcord_discord::service::Snapshot {
            status,
            ..backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap())
        })
    };
    let away = snapshot(&app, backcord_discord::service::Status::Connecting);
    app.apply(away);
    assert!(screen(&app).changed(), "still open, draft and all");
    assert!(
        input(&mut app, ChannelInput::Save).is_empty(),
        "nothing goes while Discord is away"
    );
    let back = snapshot(&app, backcord_discord::service::Status::Online);
    app.apply(back);
    assert!(change(&input(&mut app, ChannelInput::Save)).is_some());
    app.apply(Event::OverwritesChanged {
        room: NEWS.into(),
        result: Err("no".into()),
    });

    // A question asked before Discord went away waits for it too.
    input(&mut app, ChannelInput::Undo);
    input(&mut app, ChannelInput::Sync);
    let away = snapshot(&app, backcord_discord::service::Status::Connecting);
    app.apply(away);
    assert!(input(&mut app, ChannelInput::Confirm).is_empty());
    assert!(screen(&app).permissions.confirm.is_some());
}

/// Local Edits show a channel under another name, here only: its settings
/// and a copy of it start from the name Discord has, so the local one is
/// never sent back.
#[test]
fn a_locally_edited_channel_is_renamed_and_copied_from_its_real_name() {
    const TALK: &str = "discord:10:4";
    let mut app = discord_server();
    // Alice may manage channels, and the server is published as Local
    // Edits lay it: a copy with the names shown, holding the real one.
    change_server(&mut app, |server| {
        let roles = Arc::make_mut(&mut server.roles);
        *roles.get_mut("20").unwrap() |= permission::MANAGE_CHANNELS;
    });
    change_server(&mut app, |server| {
        let real = Arc::new(server.clone());
        server.text_channels[1].name = "📰 gazette".into();
        Arc::make_mut(&mut server.categories)
            .get_mut("4")
            .unwrap()
            .name = "Lobby".into();
        server.real = Some(real);
    });
    let listed = |app: &Application, id: &str| {
        app.state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map(|room| room.name.clone())
    };
    assert_eq!(listed(&app, NEWS).as_deref(), Some("📰 gazette"), "shown");
    assert_eq!(app.channel_title(NEWS), "news");
    assert_eq!(app.channel_title(TALK), "Talk");
    // A category's settings open on its name at once: the real one.
    app.dispatch(Action::OpenChannelSettings(TALK.into()));
    let (original, draft) = screen(&app).overview.clone().expect("its overview");
    assert_eq!(
        (original.name.as_str(), draft.name.as_str()),
        ("Talk", "Talk")
    );
    // A copy of the channel is named after the real one too.
    app.dispatch(Action::AskChannel(ChannelAsk::Duplicate(NEWS.into())));
    let dialog = app.state.channel_dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.name, "news");
    assert_eq!(dialog.settings.as_ref().unwrap().name, "news");
}
