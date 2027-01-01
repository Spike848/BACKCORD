//! A Discord server's settings, and the two-factor prompt Discord's
//! held-back requests open.

use super::*;
use crate::chat::{
    GuildSettings, MfaMethod, PickedPicture, RoleAction, RoleDetail, RoleManager, RoleMember,
    ServerPicture, ServerProfile, ServerRoles, ServerSettingsChange, ServerSettingsPage,
    SettingsSection,
};

/// `discord_server`, with Alice's Mods role managing the server as well.
fn managing() -> Application {
    let mut app = discord_server();
    grant_mods(&mut app, backcord_discord::ready::permission::MANAGE_GUILD);
    app
}

/// Gives the Mods role `extra` besides Kick Members and Manage Roles.
fn grant_mods(app: &mut Application, extra: u64) {
    use backcord_discord::ready::permission;
    change_server(app, |server| {
        let bits = permission::KICK_MEMBERS | permission::MANAGE_ROLES | extra;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "color": 0x3498db, "permissions": bits.to_string()}),
        );
    });
}

#[test]
fn scheduling_events_takes_create_events_or_administrator() {
    use crate::chat::Permission::CreateEvents;
    use backcord_discord::ready::permission;
    let mut app = discord_server();
    assert!(!app.may("discord:10", CreateEvents));
    grant_mods(&mut app, permission::CREATE_EVENTS);
    assert!(app.may("discord:10", CreateEvents));
    // Discord's client asks for Create Events alone.
    grant_mods(&mut app, permission::MANAGE_EVENTS);
    assert!(!app.may("discord:10", CreateEvents));
    grant_mods(&mut app, permission::MANAGE_GUILD);
    assert!(!app.may("discord:10", CreateEvents));
    grant_mods(&mut app, permission::ADMINISTRATOR);
    assert!(app.may("discord:10", CreateEvents));
}

fn profile(name: &str) -> ServerProfile {
    ServerProfile {
        name: name.into(),
        ..Default::default()
    }
}

/// The page Discord sends as Server Profile opens.
fn loaded(app: &mut Application, name: &str) {
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Profile,
        result: Ok(ServerSettingsPage::Profile(profile(name))),
    });
}

fn saved(effects: Vec<Effect>) -> ServerSettingsChange {
    match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::SaveServerSettings {
                server,
                change,
            })),
        ] => {
            assert_eq!(server, "discord:10");
            (**change).clone()
        }
        other => panic!("{} effects", other.len()),
    }
}

#[test]
fn server_settings_open_only_with_a_page_she_may_change() {
    use MenuChoice::*;
    let mut app = discord_server();
    app.state.discord_online = true;
    // Kick Members alone opens none of them.
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": backcord_discord::ready::permission::KICK_MEMBERS.to_string()}),
        );
    });
    assert!(!app.menu_choices("discord:10").contains(&ServerSettings));
    assert!(
        app.dispatch(Action::OpenServerSettings("discord:10".into()))
            .is_empty()
    );
    // Manage Roles opens Roles, and Members and Member Applications with
    // Kick Members.
    grant_mods(&mut app, 0);
    assert_eq!(
        app.settings_sections("discord:10"),
        [
            SettingsSection::Members,
            SettingsSection::Applications,
            SettingsSection::Roles,
            SettingsSection::ModBoard
        ]
    );

    grant_mods(&mut app, backcord_discord::ready::permission::MANAGE_GUILD);
    let choices = app.menu_choices("discord:10");
    let at = |choice| choices.iter().position(|known| *known == choice).unwrap();
    assert!(at(HideMuted) < at(ServerSettings) && at(ServerSettings) < at(EditServerProfile));
    assert_eq!(
        app.header_choices("discord:10")[0],
        ServerSettings,
        "after Invite, as Discord's dropdown has it"
    );
    assert_eq!(
        app.settings_sections("discord:10"),
        [
            SettingsSection::Profile,
            SettingsSection::Engagement,
            SettingsSection::BoostPerks,
            SettingsSection::Members,
            SettingsSection::Applications,
            SettingsSection::Roles,
            SettingsSection::Invites,
            SettingsSection::Access,
            SettingsSection::Safety,
            SettingsSection::AutoMod,
            SettingsSection::ModBoard,
            SettingsSection::Template,
            SettingsSection::Backup
        ]
    );

    // Opening asks Discord for the first page.
    assert!(matches!(
        app.dispatch(Action::OpenServerSettings("discord:10:11".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ServerSettings { server, section }))]
            if server == "discord:10" && *section == SettingsSection::Profile
    ));
    assert!(app.state.server_settings.as_ref().unwrap().loading());

    // Losing Manage Server closes them.
    grant_mods(&mut app, 0);
    assert!(app.state.server_settings.is_none());
}

#[test]
fn server_profile_saves_what_changed_and_waits_for_reset_or_save_to_leave() {
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    // A page from another server, or another page, is dropped.
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:11".into(),
        section: SettingsSection::Profile,
        result: Ok(ServerSettingsPage::Profile(profile("Other"))),
    });
    assert!(app.state.server_settings.as_ref().unwrap().loading());
    loaded(&mut app, "Test");
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.loading() && !settings.changed());

    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Where we talk ".into(),
    });
    assert!(app.state.server_settings.as_ref().unwrap().changed());

    // Leaving with changes shakes the bar instead.
    app.dispatch(Action::CloseServerSettings);
    let settings = app.state.server_settings.as_ref().unwrap();
    assert_eq!(settings.nudge, 1);

    // A name Discord refuses holds the save back.
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Name,
        text: "T".into(),
    });
    assert!(app.dispatch(Action::SaveServerSettings).is_empty());
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Name,
        text: "Test".into(),
    });
    let ServerSettingsChange::Profile {
        name,
        description,
        icon,
        ..
    } = saved(app.dispatch(Action::SaveServerSettings))
    else {
        panic!("Server Profile's change");
    };
    assert_eq!(
        (name, description.as_deref(), icon.is_none()),
        (None, Some("Where we talk"), true)
    );
    assert!(app.state.server_settings.as_ref().unwrap().saving);
    // Nothing changes while Discord takes it.
    app.dispatch(Action::UndoServerSettings);
    assert!(app.state.server_settings.as_ref().unwrap().changed());

    // A refusal keeps the draft to try again.
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Err("Couldn't save the changes: no".into()),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && settings.changed());
    assert!(settings.error.as_deref().unwrap().contains("no"));

    // Discord's answer is the page as it now stands.
    saved(app.dispatch(Action::SaveServerSettings));
    let mut now = profile("Test");
    now.description = "Where we talk".into();
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Profile(now)),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && !settings.changed() && settings.error.is_none());
    app.dispatch(Action::CloseServerSettings);
    assert!(app.state.server_settings.is_none());
}

#[test]
fn leaving_with_changes_shakes_twice_then_closes_without_them() {
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Draft".into(),
    });
    app.dispatch(Action::CloseServerSettings);
    app.dispatch(Action::CloseServerSettings);
    let settings = app.state.server_settings.as_ref().unwrap();
    assert_eq!((settings.nudge, settings.refused), (2, 2));
    // Reset starts the count again.
    app.dispatch(Action::UndoServerSettings);
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Draft".into(),
    });
    app.dispatch(Action::CloseServerSettings);
    assert!(app.state.server_settings.is_some());
    app.dispatch(Action::CloseServerSettings);
    app.dispatch(Action::CloseServerSettings);
    assert!(app.state.server_settings.is_none(), "the third try closes");
}

#[test]
fn a_change_to_the_draft_starts_the_leaving_count_again() {
    let mut app = managing();
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    let write = |app: &mut Application, text: &str| {
        app.dispatch(Action::WriteServerSetting {
            field: SettingsText::Description,
            text: text.into(),
        });
    };
    write(&mut app, "Draft");
    app.dispatch(Action::CloseServerSettings);
    app.dispatch(Action::CloseServerSettings);
    write(&mut app, "Draft, longer");
    app.dispatch(Action::CloseServerSettings);
    assert_eq!(app.state.server_settings.as_ref().unwrap().refused, 1);
}

#[test]
fn a_draft_waits_in_the_settings_while_discord_reconnects() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = managing();
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Draft".into(),
    });
    app.apply(discord_event(Snapshot {
        status: Status::Connecting,
        servers: vec![],
        ..Snapshot::clone(app.discord.as_ref().unwrap())
    }));
    assert!(app.state.server_settings.as_ref().unwrap().changed());
}

#[test]
fn the_backend_stopping_fails_a_save_and_keeps_its_draft() {
    use crate::application::WebhookInput;
    use backcord_discord::ready::permission;
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.stopped();
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.loading(), "says why instead of loading");
    assert_eq!(settings.error.as_deref(), Some(STOPPED));

    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Draft".into(),
    });
    saved(app.dispatch(Action::SaveServerSettings));
    app.stopped();
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && settings.changed() && settings.ready());
    assert_eq!(settings.error.as_deref(), Some(STOPPED));

    // A page with its own busy flag.
    let mut app = discord_server();
    grant_mods(
        &mut app,
        permission::MANAGE_WEBHOOKS | permission::MANAGE_GUILD,
    );
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Webhooks));
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Webhooks,
        result: Ok(ServerSettingsPage::Webhooks(vec![crate::chat::Webhook {
            id: "1".into(),
            name: "Hook".into(),
            channel: "11".into(),
            kind: 1,
            ..Default::default()
        }])),
    });
    for input in [
        WebhookInput::Open("1".into()),
        WebhookInput::Name("Deploys".into()),
        WebhookInput::Save,
    ] {
        app.dispatch(Action::Webhooks(input));
    }
    let page = |app: &Application| match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Webhooks(page)) => page.clone(),
        _ => panic!("Integrations"),
    };
    assert!(page(&app).busy);
    app.stopped();
    let page = page(&app);
    assert!(!page.busy);
    assert_eq!(page.error.as_deref(), Some(STOPPED));
    assert_eq!(page.open.map(|open| open.name).as_deref(), Some("Deploys"));
}

/// Integrations has no bar: a webhook's draft is held back once, saying so.
#[test]
fn a_webhooks_draft_is_held_back_once() {
    use crate::application::WebhookInput;
    use backcord_discord::ready::permission;
    let mut app = discord_server();
    grant_mods(
        &mut app,
        permission::MANAGE_WEBHOOKS | permission::MANAGE_GUILD,
    );
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Webhooks));
    let hook = |id: &str| crate::chat::Webhook {
        id: id.into(),
        name: format!("Hook {id}"),
        channel: "11".into(),
        kind: 1,
        ..Default::default()
    };
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Webhooks,
        result: Ok(ServerSettingsPage::Webhooks(vec![hook("1"), hook("2")])),
    });
    let shown = |app: &Application| match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Webhooks(page)) => (
            page.open.as_ref().map(|open| open.id.clone()),
            page.error.is_some(),
        ),
        _ => panic!("Integrations"),
    };
    let input = |app: &mut Application, input| {
        app.dispatch(Action::Webhooks(input));
    };
    input(&mut app, WebhookInput::Open("1".into()));
    input(&mut app, WebhookInput::Name("Deploys".into()));
    input(&mut app, WebhookInput::Open("2".into()));
    assert_eq!(shown(&app), (Some("1".into()), true), "held, saying so");
    input(&mut app, WebhookInput::Name("Deploys 2".into()));
    assert_eq!(shown(&app), (Some("1".into()), false), "changed again");
    app.dispatch(Action::CloseServerSettings);
    assert_eq!(shown(&app), (Some("1".into()), true));
    input(&mut app, WebhookInput::Open("2".into()));
    assert_eq!(shown(&app), (Some("2".into()), false), "the second try");

    // A picture still being read for one doesn't land on another.
    let reading = |app: &Application| {
        let settings = app.state.server_settings.as_ref().unwrap();
        settings.reading.is_some()
    };
    app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Webhook,
        path: "hook.png".into(),
    });
    assert!(reading(&app));
    input(&mut app, WebhookInput::Open("1".into()));
    assert!(!reading(&app));
    app.dispatch(Action::CloseServerSettings);
    assert!(app.state.server_settings.is_none(), "nothing unsaved");
}

#[test]
fn server_profile_follows_a_rename_elsewhere_unless_its_draft_renamed_it() {
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    change_server(&mut app, |server| server.name = "Crew".into());
    let Some(SettingsPage::Profile(page)) = &app.state.server_settings.as_ref().unwrap().page
    else {
        panic!("Server Profile");
    };
    assert_eq!(
        (page.name.as_str(), page.original.name.as_str()),
        ("Crew", "Crew")
    );

    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Name,
        text: "Mine".into(),
    });
    change_server(&mut app, |server| server.name = "Crew 2".into());
    let Some(SettingsPage::Profile(page)) = &app.state.server_settings.as_ref().unwrap().page
    else {
        panic!("Server Profile");
    };
    assert_eq!(page.name, "Mine");
}

#[test]
fn an_icon_is_read_then_saved_and_an_animated_one_takes_level_1() {
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    let picked = |mime| PickedPicture {
        mime,
        data: Arc::from(&b"picture"[..]),
        preview: Arc::new(chat::Picture::default()),
        studio: None,
    };
    let read = |app: &mut Application, mime| {
        let effects = app.dispatch(Action::PickServerPicture {
            kind: ServerPicture::Icon,
            path: "icon.png".into(),
        });
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::ServerPicture { .. }
            ))]
        ));
        app.apply(Event::ServerPicture {
            kind: ServerPicture::Icon,
            path: "icon.png".into(),
            result: Ok(picked(mime)),
        });
    };
    read(&mut app, "image/gif");
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(settings.error.as_deref().unwrap().contains("level 1"));
    assert!(!settings.changed());

    read(&mut app, "image/png");
    let ServerSettingsChange::Profile { icon, .. } =
        saved(app.dispatch(Action::SaveServerSettings))
    else {
        panic!("Server Profile's change");
    };
    assert_eq!(icon.flatten().map(|icon| icon.mime), Some("image/png"));
}

/// `managing`'s settings open at `section`, with `settings` from Discord.
fn guild_page(section: SettingsSection, settings: GuildSettings) -> Application {
    let mut app = managing();
    app.state.discord_online = true;
    open_guild_page(&mut app, section, settings);
    app
}

fn open_guild_page(app: &mut Application, section: SettingsSection, settings: GuildSettings) {
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(app, "Test");
    assert!(matches!(
        app.dispatch(Action::ServerSettingsSection(section)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ServerSettings { section: asked, .. }))]
            if *asked == section
    ));
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section,
        result: Ok(ServerSettingsPage::Guild(settings)),
    });
}

/// Engagement's fields of a save.
type Engagement = (
    Option<Option<String>>,
    Option<u64>,
    Option<Option<String>>,
    Option<u32>,
);

fn engagement(effects: Vec<Effect>) -> Engagement {
    match saved(effects) {
        ServerSettingsChange::Guild {
            system_channel,
            system_flags,
            afk_channel,
            afk_timeout,
            ..
        } => (system_channel, system_flags, afk_channel, afk_timeout),
        _ => panic!("a guild change"),
    }
}

#[test]
fn engagement_picks_channels_and_system_messages_as_discords_page_does() {
    let mut app = guild_page(
        SettingsSection::Engagement,
        GuildSettings {
            system_channel: Some("11".into()),
            afk_timeout: 300,
            ..Default::default()
        },
    );
    assert_eq!(
        app.settings_channels("discord:10", false),
        [
            ("11".to_owned(), "general".to_owned()),
            ("12".into(), "news".into()),
            ("13".into(), "memes".into())
        ]
    );
    assert_eq!(
        app.settings_channels("discord:10", true),
        [("14".to_owned(), "Lounge".to_owned())]
    );

    // No timeout without an inactive channel, as Discord greys it out.
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::AfkTimeout(900)));
    assert!(!app.state.server_settings.as_ref().unwrap().changed());
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::AfkChannel(
        Some("14".into()),
    )));
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::AfkTimeout(900)));
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::AfkTimeout(7)));
    app.dispatch(Action::ToggleServerSetting(SettingsToggle::SystemMessage(
        WELCOME,
    )));
    assert_eq!(
        engagement(app.dispatch(Action::SaveServerSettings)),
        (None, Some(WELCOME), Some(Some("14".into())), Some(900))
    );

    // Once saved, Boost Perks opens.
    let settings = GuildSettings {
        system_flags: WELCOME,
        afk_channel: Some("14".into()),
        afk_timeout: 900,
        ..Default::default()
    };
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Guild(settings.clone())),
    });
    app.apply(Event::ServerSettingsChanged {
        server: "discord:10".into(),
        settings: Box::new(settings),
    });
    assert!(!app.state.server_settings.as_ref().unwrap().changed());
    assert!(matches!(
        app.dispatch(Action::ServerSettingsSection(SettingsSection::BoostPerks))
            .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerSettings { .. }
        ))]
    ));
}

#[test]
fn a_change_elsewhere_reaches_an_open_page_but_not_its_draft() {
    let mut app = guild_page(
        SettingsSection::Engagement,
        GuildSettings {
            system_channel: Some("11".into()),
            ..Default::default()
        },
    );
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
        1,
    )));
    app.apply(Event::ServerSettingsChanged {
        server: "discord:10".into(),
        settings: Box::new(GuildSettings {
            system_channel: Some("12".into()),
            default_notifications: 0,
            ..Default::default()
        }),
    });
    let Some(SettingsPage::Engagement(page)) = &app.state.server_settings.as_ref().unwrap().page
    else {
        panic!("Engagement");
    };
    assert_eq!(page.system_channel.as_deref(), Some("12"));
    assert_eq!(page.default_notifications, 1, "her own choice stays");
}

/// A save that failed on its second part: what Discord took is no change
/// any more, so only the rest is sent again.
#[test]
fn a_save_half_taken_leaves_only_the_rest_unsaved() {
    let mut app = guild_page(SettingsSection::Engagement, GuildSettings::default());
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
        1,
    )));
    assert_eq!(app.dispatch(Action::SaveServerSettings).len(), 1);
    app.apply(Event::ServerSettingsChanged {
        server: "discord:10".into(),
        settings: Box::new(GuildSettings {
            default_notifications: 1,
            ..Default::default()
        }),
    });
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Err("the server widget wasn't saved".into()),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(settings.error.is_some() && !settings.saving);
    assert!(!settings.changed(), "the notifications were taken");
}

/// Discord's answer to a save of the rest says nothing of the widget, whose
/// block would go from the page.
#[test]
fn saving_the_rest_of_engagement_keeps_the_widget() {
    let widget = crate::chat::ServerWidget {
        enabled: true,
        channel: Some("11".into()),
    };
    let mut app = guild_page(
        SettingsSection::Engagement,
        GuildSettings {
            widget: Some(widget.clone()),
            ..Default::default()
        },
    );
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
        1,
    )));
    assert_eq!(app.dispatch(Action::SaveServerSettings).len(), 1);
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Guild(GuildSettings {
            default_notifications: 1,
            ..Default::default()
        })),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.changed());
    let Some(SettingsPage::Engagement(page)) = &settings.page else {
        panic!("Engagement");
    };
    assert_eq!(page.widget, Some(widget));
    assert_eq!(page.default_notifications, 1);
}

#[test]
fn boost_perks_unlock_each_picture_at_its_level() {
    let mut app = guild_page(
        SettingsSection::BoostPerks,
        GuildSettings {
            premium_tier: 1,
            ..Default::default()
        },
    );
    // A banner takes level 2.
    assert!(
        app.dispatch(Action::PickServerPicture {
            kind: ServerPicture::Banner,
            path: "banner.png".into(),
        })
        .is_empty()
    );
    assert_eq!(
        app.dispatch(Action::PickServerPicture {
            kind: ServerPicture::Splash,
            path: "splash.gif".into(),
        })
        .len(),
        1
    );
    let picked = |mime| PickedPicture {
        mime,
        data: Arc::from(&b"picture"[..]),
        preview: Arc::new(chat::Picture::default()),
        studio: None,
    };
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Splash,
        path: "splash.gif".into(),
        result: Ok(picked("image/gif")),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(settings.error.is_some() && !settings.changed());

    app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Splash,
        path: "splash.png".into(),
    });
    assert!(
        app.dispatch(Action::SaveServerSettings).is_empty(),
        "while it's read"
    );
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Splash,
        path: "splash.png".into(),
        result: Ok(picked("image/png")),
    });
    app.dispatch(Action::ToggleServerSetting(SettingsToggle::ProgressBar));
    let ServerSettingsChange::Guild {
        splash,
        progress_bar,
        banner,
        ..
    } = saved(app.dispatch(Action::SaveServerSettings))
    else {
        panic!("a guild change");
    };
    assert_eq!(
        splash.flatten().map(|splash| splash.mime),
        Some("image/png")
    );
    assert_eq!((progress_bar, banner.is_none()), (Some(true), true));
}

#[test]
fn a_held_back_request_asks_for_two_factor_authentication() {
    let mut app = discord_server();
    let methods = vec![MfaMethod::Passkey, MfaMethod::App, MfaMethod::Sms];
    assert!(app.apply(Event::MfaRequired { id: 7, methods }).is_empty());
    let prompt = app.mfa_prompt().unwrap();
    assert_eq!(
        prompt.method,
        Some(MfaMethod::App),
        "a passkey takes Discord's app"
    );

    // Six digits, as Discord's client checks.
    app.dispatch(Action::WriteMfa("12 345".into()));
    assert!(app.dispatch(Action::ConfirmMfa).is_empty());
    app.dispatch(Action::WriteMfa(" 123 456".into()));
    assert!(matches!(
        app.dispatch(Action::ConfirmMfa).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::FinishMfa { id: 7, method: MfaMethod::App, code }))]
            if code == "123456"
    ));
    assert!(app.mfa_prompt().unwrap().busy);
    app.apply(Event::MfaFinished {
        id: 7,
        result: Err("That didn't work. Check it and try again.".into()),
    });
    let prompt = app.mfa_prompt().unwrap();
    assert!(!prompt.busy && prompt.error.is_some());

    // A text goes out as its way is chosen.
    assert!(matches!(
        app.dispatch(Action::ChooseMfa(Some(MfaMethod::Sms)))
            .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::TextMfa(
            7
        )))]
    ));
    app.apply(Event::MfaTexted {
        id: 7,
        result: Ok("******1234".into()),
    });
    assert_eq!(
        app.mfa_prompt().unwrap().phone.as_deref(),
        Some("******1234")
    );
    assert!(
        app.dispatch(Action::ChooseMfa(Some(MfaMethod::Backup)))
            .is_empty(),
        "Discord didn't offer it"
    );

    // Another held at once waits its turn; taking one shows the next.
    app.apply(Event::MfaRequired {
        id: 8,
        methods: vec![MfaMethod::Backup, MfaMethod::Password],
    });
    assert_eq!(app.mfa_prompt().unwrap().id, 7);
    app.apply(Event::MfaFinished {
        id: 7,
        result: Ok(()),
    });
    let prompt = app.mfa_prompt().unwrap();
    assert_eq!((prompt.id, prompt.method), (8, Some(MfaMethod::Backup)));
    // Discord's warning first, each time a backup code is chosen.
    assert!(prompt.warning());
    assert!(app.dispatch(Action::ConfirmMfa).is_empty());
    assert!(!app.mfa_prompt().unwrap().warning());
    app.dispatch(Action::WriteMfa("abcd-efgh".into()));
    assert_eq!(prompt_answer(&app), "abcdefgh");
    app.dispatch(Action::ChooseMfa(Some(MfaMethod::Password)));
    app.dispatch(Action::ChooseMfa(Some(MfaMethod::Backup)));
    assert!(app.mfa_prompt().unwrap().warning());

    // Cancelling fails the request waiting on it.
    assert!(matches!(
        app.dispatch(Action::CancelMfa).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::CancelMfa(8)
        ))]
    ));
    assert!(app.mfa_prompt().is_none());

    // The account going cancels every one waiting, before it goes.
    for id in [9, 10] {
        app.apply(Event::MfaRequired {
            id,
            methods: vec![MfaMethod::Password],
        });
    }
    let cancelled: Vec<u64> = app
        .stop_every_deletion()
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::CancelMfa(id))) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(cancelled, [9, 10]);
    assert!(app.mfa_prompt().is_none());
}

fn prompt_answer(app: &Application) -> String {
    app.mfa_prompt().unwrap().answer()
}

/// A role as Discord sends it to Roles.
fn detail(id: &str, name: &str, position: i64, permissions: u64) -> RoleDetail {
    RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        permissions,
        members: 1,
        ..Default::default()
    }
}

/// The fixture's roles, as Roles shows them: Bot, Mods (hers), Helpers and
/// @everyone.
fn roles() -> ServerRoles {
    use backcord_discord::ready::permission;
    let mods = permission::KICK_MEMBERS | permission::MANAGE_ROLES;
    ServerRoles {
        roles: vec![
            RoleDetail {
                managed: Some(RoleManager::Bot),
                ..detail("40", "Bot", 3, 0)
            },
            detail("20", "Mods", 2, mods),
            detail("30", "Helpers", 1, 0),
            detail("10", "@everyone", 0, permission::VIEW_CHANNEL),
        ],
        ..Default::default()
    }
}

/// `managing`'s settings open on Roles, as Discord sent them.
fn roles_page() -> Application {
    roles_page_with(roles())
}

fn roles_page_with(roles: ServerRoles) -> Application {
    let mut app = managing();
    app.state.discord_online = true;
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    loaded(&mut app, "Test");
    assert!(matches!(
        app.dispatch(Action::ServerSettingsSection(SettingsSection::Roles))
            .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerSettings {
                section: SettingsSection::Roles,
                ..
            }
        ))]
    ));
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Roles,
        result: Ok(ServerSettingsPage::Roles(roles)),
    });
    app
}

fn roles_of(app: &Application) -> &RolesPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Roles(page)) => page,
        _ => panic!("Roles"),
    }
}

fn role_action(effects: Vec<Effect>) -> RoleAction {
    match effects.as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::RoleAction { server, action }))] => {
            assert_eq!(server, "discord:10");
            action.clone()
        }
        other => panic!("{} effects", other.len()),
    }
}

#[test]
fn roles_lock_what_ranks_at_or_above_her_highest() {
    use backcord_discord::ready::permission;
    let mut app = roles_page();
    let rules = app.role_rules("discord:10");
    assert_eq!(rules.lock("40", 3), Some(RoleLock::Higher));
    assert_eq!(rules.lock("20", 2), Some(RoleLock::Highest));
    assert_eq!(rules.lock("30", 1), None);
    assert_eq!(
        rules.permission_lock("30", permission::ADMINISTRATOR, false),
        Some(PermissionLock::NotHeld)
    );

    // Her own highest role can't change, nor can it move.
    app.dispatch(Action::Roles(RoleInput::Open(Some("20".into()))));
    app.dispatch(Action::Roles(RoleInput::Name("Mine".into())));
    assert!(!app.state.server_settings.as_ref().unwrap().changed());
    app.dispatch(Action::Roles(RoleInput::Move {
        role: "30".into(),
        to: 0,
    }));
    assert_eq!(roles_of(&app).order, ["40", "20", "30"]);

    // Helpers takes what she holds, not what she doesn't.
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Permission(
        permission::KICK_MEMBERS,
    )));
    app.dispatch(Action::Roles(RoleInput::Permission(
        permission::ADMINISTRATOR,
    )));
    app.dispatch(Action::Roles(RoleInput::Name("Helpers+".into())));
    app.dispatch(Action::Roles(RoleInput::Color(DEFAULT_ROLE_COLOR)));
    let Some(ServerSettingsChange::Roles { positions, role }) =
        app.state.server_settings.as_ref().unwrap().change()
    else {
        panic!("a roles change");
    };
    assert!(positions.is_empty());
    let role = role.unwrap();
    assert_eq!(
        (role.name.as_str(), role.permissions, role.color),
        ("Helpers+", permission::KICK_MEMBERS, 0)
    );

    // Another role waits for the bar.
    app.dispatch(Action::Roles(RoleInput::Open(Some("10".into()))));
    let settings = app.state.server_settings.as_ref().unwrap();
    assert_eq!(settings.nudge, 1);
    assert_eq!(roles_of(&app).open.as_ref().unwrap().id, "30");
}

#[test]
fn a_roles_style_is_solid_a_gradient_or_holographic_where_boosts_allow() {
    use crate::application::{HOLOGRAPHIC, RoleStyle};
    let role = |app: &Application| match app.state.server_settings.as_ref().unwrap().change() {
        Some(ServerSettingsChange::Roles { role, .. }) => role,
        _ => None,
    };
    let colours = |app: &Application| {
        let role = role(app).unwrap();
        (role.color, role.secondary_color, role.tertiary_color)
    };
    // Without the server's ENHANCED_ROLE_COLORS, only Solid.
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Style(RoleStyle::Gradient)));
    assert!(role(&app).is_none());

    let mut boosted = roles();
    boosted.role_styles = true;
    let mut app = roles_page_with(boosted);
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Color(0x123456)));
    app.dispatch(Action::Roles(RoleInput::Style(RoleStyle::Gradient)));
    assert_eq!(colours(&app), (0x123456, Some(DEFAULT_ROLE_COLOR), None));
    app.dispatch(Action::Roles(RoleInput::SecondaryColor(0x00ff00)));
    app.dispatch(Action::Roles(RoleInput::Color(0x111111)));
    assert_eq!(colours(&app), (0x111111, Some(0x00ff00), None));
    app.dispatch(Action::Roles(RoleInput::Style(RoleStyle::Holographic)));
    let (first, second, third) = HOLOGRAPHIC;
    assert_eq!(colours(&app), (first, Some(second), Some(third)));
    // A gradient made of no colour and turned back leaves no change.
    let mut plain = roles_page_with({
        let mut boosted = roles();
        boosted.role_styles = true;
        boosted.roles[2].color = 0;
        boosted
    });
    plain.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    plain.dispatch(Action::Roles(RoleInput::Style(RoleStyle::Gradient)));
    assert_eq!(role(&plain).unwrap().color, DEFAULT_ROLE_COLOR);
    plain.dispatch(Action::Roles(RoleInput::Style(RoleStyle::Solid)));
    assert!(role(&plain).is_none());
    // A colour picked makes a holographic role solid.
    app.dispatch(Action::Roles(RoleInput::Color(0x222222)));
    assert_eq!(colours(&app), (0x222222, None, None));
    app.dispatch(Action::Roles(RoleInput::SecondaryColor(0x00ff00)));
    assert_eq!(
        colours(&app),
        (0x222222, None, None),
        "a solid role has no second"
    );
}

#[test]
fn a_role_takes_any_colour_and_an_emoji_in_its_pictures_place() {
    let mut boosted = roles();
    boosted.role_icons = true;
    boosted.roles[2].icon = Some("abc".into());
    let mut app = roles_page_with(boosted);
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    let role = |app: &Application| match app.state.server_settings.as_ref().unwrap().change() {
        Some(ServerSettingsChange::Roles { role, .. }) => role,
        _ => None,
    };
    app.dispatch(Action::Roles(RoleInput::Color(0x123456)));
    assert_eq!(role(&app).unwrap().color, 0x123456);
    app.dispatch(Action::Roles(RoleInput::Color(DEFAULT_ROLE_COLOR)));
    assert!(role(&app).is_none());

    // Only an emoji, which takes the picture's place.
    app.dispatch(Action::Roles(RoleInput::Emoji("abc".into())));
    assert!(role(&app).is_none());
    // A picture still being read when it's picked is let go.
    let pick = app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::RoleIcon,
        path: "icon.png".into(),
    });
    assert_eq!(pick.len(), 1);
    app.dispatch(Action::Roles(RoleInput::Emoji(" 🔥 ".into())));
    assert!(
        app.state
            .server_settings
            .as_ref()
            .unwrap()
            .reading
            .is_none()
    );
    let change = role(&app).unwrap();
    assert_eq!(change.unicode_emoji.as_deref(), Some("🔥"));
    assert!(matches!(change.icon, Some(None)), "the picture goes");
    // Remove Icon takes both.
    app.dispatch(Action::RemoveServerPicture(ServerPicture::RoleIcon));
    let change = role(&app).unwrap();
    assert!(change.unicode_emoji.is_none() && matches!(change.icon, Some(None)));
}

#[test]
fn the_owner_reorders_roles_and_saves_the_order_first() {
    let mut app = roles_page();
    change_server(&mut app, |server| server.owner_id = Some("1".into()));
    app.dispatch(Action::Roles(RoleInput::Move {
        role: "30".into(),
        to: 0,
    }));
    assert_eq!(roles_of(&app).order, ["30", "40", "20"]);
    let ServerSettingsChange::Roles { positions, role } =
        saved(app.dispatch(Action::SaveServerSettings))
    else {
        panic!("a roles change");
    };
    assert_eq!(
        positions,
        [
            ("30".to_owned(), 3),
            ("40".to_owned(), 2),
            ("20".to_owned(), 1)
        ]
    );
    assert!(role.is_none());

    // Discord's answer replaces the page.
    let mut moved = roles();
    moved.roles[2].position = 3;
    moved.roles[0].position = 2;
    moved.roles[1].position = 1;
    moved.roles.sort_by_key(|role| -role.position);
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Roles(moved)),
    });
    assert!(!app.state.server_settings.as_ref().unwrap().changed());
    assert_eq!(roles_of(&app).order, ["30", "40", "20"]);
}

#[test]
fn a_role_changed_elsewhere_reaches_the_open_role_but_not_its_draft() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Name("Mine".into())));
    app.apply(Event::ServerRoleChanged {
        server: "discord:10".into(),
        role: Box::new(RoleDetail {
            hoist: true,
            ..detail("30", "Theirs", 1, 0)
        }),
    });
    let page = roles_of(&app);
    let draft = page.open.as_ref().unwrap();
    assert_eq!((draft.name.as_str(), draft.hoist), ("Mine", true));
    assert_eq!(page.role("30").unwrap().members, 1, "the count stays");
    app.apply(Event::ServerRoleDeleted {
        server: "discord:10".into(),
        role: "30".into(),
    });
    assert!(roles_of(&app).open.is_none());
}

#[test]
fn making_copying_and_deleting_go_at_once_and_open_what_they_made() {
    let mut app = roles_page();
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Create))),
        RoleAction::Create
    ));
    assert!(app.state.server_settings.as_ref().unwrap().saving);
    let mut made = roles();
    made.roles.insert(3, detail("50", "new role", 1, 0));
    made.open = Some("50".into());
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Roles(made)),
    });
    assert_eq!(roles_of(&app).open.as_ref().unwrap().id, "50");

    // A copy is named as Discord names it; Bot, managed, has none.
    let RoleAction::Duplicate { role, name } =
        role_action(app.dispatch(Action::Roles(RoleInput::Duplicate("30".into()))))
    else {
        panic!("a copy");
    };
    assert_eq!((role.id.as_str(), name.as_str()), ("30", "Helpers copy"));
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Err("no".into()),
    });
    assert!(
        app.dispatch(Action::Roles(RoleInput::Duplicate("40".into())))
            .is_empty()
    );

    // Deleting asks first.
    assert!(
        app.dispatch(Action::Roles(RoleInput::Delete("30".into())))
            .is_empty()
    );
    assert_eq!(
        roles_of(&app).confirm,
        Some(RoleConfirm::Delete("30".into()))
    );
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Confirm))),
        RoleAction::Delete(role) if role == "30"
    ));
}

#[test]
fn links_lists_a_roles_requirements_and_clears_them() {
    use crate::chat::RoleLink;
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    // Nothing listed yet: Clear all does nothing.
    assert!(
        app.dispatch(Action::Roles(RoleInput::ClearLinks))
            .is_empty()
    );
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Links)))),
        RoleAction::Links(role) if role == "30"
    ));
    let twitch = RoleLink {
        connection: "Twitch".into(),
        test: Some("account_age ≥ 30".into()),
    };
    app.apply(Event::RoleLinks {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![vec![twitch.clone()]]),
    });
    let links = |app: &Application| roles_of(app).open.as_ref().unwrap().links.clone();
    assert_eq!(links(&app), Some(Ok(vec![vec![twitch.clone()]])));
    // Undoing the draft keeps them, as the tab doesn't ask again.
    app.dispatch(Action::UndoServerSettings);
    assert_eq!(links(&app), Some(Ok(vec![vec![twitch.clone()]])));
    // Back on the tab, they aren't asked for again.
    app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Display)));
    assert!(
        app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Links)))
            .is_empty()
    );

    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::ClearLinks))),
        RoleAction::ClearLinks(role) if role == "30"
    ));
    assert!(
        app.dispatch(Action::Roles(RoleInput::ClearLinks))
            .is_empty(),
        "once"
    );
    // A refusal keeps them, and says why.
    app.apply(Event::RoleLinks {
        server: "discord:10".into(),
        role: "30".into(),
        result: Err("That didn't work: 403".into()),
    });
    assert_eq!(links(&app), Some(Ok(vec![vec![twitch]])));
    assert!(app.state.server_settings.as_ref().unwrap().error.is_some());
    role_action(app.dispatch(Action::Roles(RoleInput::ClearLinks)));
    app.apply(Event::RoleLinks {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![]),
    });
    assert_eq!(links(&app), Some(Ok(vec![])));
    // Nothing to clear now; no change waits for Save Changes.
    assert!(
        app.dispatch(Action::Roles(RoleInput::ClearLinks))
            .is_empty()
    );
    assert!(
        app.state
            .server_settings
            .as_ref()
            .unwrap()
            .change()
            .is_none()
    );
}

#[test]
fn manage_members_lists_adds_and_removes_members() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Members)))),
        RoleAction::Members(role) if role == "30"
    ));
    let member = |id: &str, name: &str| RoleMember {
        id: id.into(),
        name: name.into(),
        username: Some(name.to_lowercase()),
        avatar: format!("https://cdn/{id}.png"),
    };
    app.apply(Event::RoleHolders {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![member("2", "Bob"), member("3", "Carol")]),
        count: None,
    });
    app.dispatch(Action::Roles(RoleInput::MemberSearch("car".into())));
    assert_eq!(roles_of(&app).shown_members().len(), 1);

    // Remove member asks first.
    app.dispatch(Action::Roles(RoleInput::RemoveMember("3".into())));
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Confirm))),
        RoleAction::RemoveMember { role, member } if role == "30" && member == "3"
    ));
    // The others stay listed while Discord takes it.
    let listed = |app: &Application| -> Vec<String> {
        let draft = roles_of(app).open.as_ref().expect("the role");
        let members = draft.members.as_ref().expect("still listed");
        let members = members.as_ref().expect("no refusal");
        members.iter().map(|member| member.id.clone()).collect()
    };
    assert_eq!(listed(&app), ["2"]);
    app.apply(Event::RoleHolders {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![member("2", "Bob")]),
        count: Some(1),
    });

    // Add Members finds those without the role.
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::AddMembers))),
        RoleAction::FindMembers(query) if query.is_empty()
    ));
    app.apply(Event::RoleCandidates {
        server: "discord:10".into(),
        query: String::new(),
        members: vec![member("2", "Bob"), member("4", "Dave")],
    });
    let found: Vec<String> = roles_of(&app)
        .adding
        .as_ref()
        .unwrap()
        .found
        .iter()
        .map(|member| member.id.clone())
        .collect();
    assert_eq!(found, ["4"]);
    // A search that isn't answered says so rather than nobody.
    app.dispatch(Action::Roles(RoleInput::FindCandidates("zed".into())));
    assert!(roles_of(&app).adding.as_ref().unwrap().finding);
    app.apply(Event::RoleFindFailed {
        server: "discord:10".into(),
        query: "zed".into(),
        why: "no".into(),
    });
    let adding = roles_of(&app).adding.as_ref().unwrap();
    assert_eq!(
        (adding.finding, adding.failed.as_deref()),
        (false, Some("no"))
    );
    app.dispatch(Action::Roles(RoleInput::Pick("4".into())));
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::AddPicked))),
        RoleAction::AddMembers { role, members } if role == "30" && members == ["4"]
    ));
    assert_eq!(listed(&app), ["2", "4"]);
    let count = |app: &Application| {
        let roles = &roles_of(app).original.roles;
        let role = roles.iter().find(|role| role.id == "30");
        role.expect("the role").members
    };
    assert_eq!(count(&app), 2);
}

/// Discord refusing to take a role from a member, or to give it, puts the
/// list and the count back and says why.
#[test]
fn a_refused_change_to_a_roles_members_is_undone() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Members)));
    let member = |id: &str| RoleMember {
        id: id.into(),
        name: format!("Member {id}"),
        username: None,
        avatar: String::new(),
    };
    app.apply(Event::RoleHolders {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![member("2"), member("3")]),
        count: Some(2),
    });
    let stands = |app: &Application| {
        let page = roles_of(app);
        let ids: Vec<String> = page
            .shown_members()
            .iter()
            .map(|member| member.id.clone())
            .collect();
        (ids, page.role("30").expect("the role").members)
    };
    let before = (vec!["2".to_owned(), "3".to_owned()], 2);
    let refused = |members: &str, added| Event::RoleMembersRefused {
        server: "discord:10".into(),
        role: "30".into(),
        members: vec![members.into()],
        added,
        why: "That didn't work: 403".into(),
    };

    app.dispatch(Action::Roles(RoleInput::RemoveMember("2".into())));
    role_action(app.dispatch(Action::Roles(RoleInput::Confirm)));
    assert_eq!(stands(&app), (vec!["3".to_owned()], 1));
    app.apply(refused("2", false));
    assert_eq!(stands(&app), before, "back in their place");
    assert!(app.state.server_settings.as_ref().unwrap().error.is_some());
    app.apply(refused("2", false));
    assert_eq!(stands(&app), before, "undone once");

    role_action(app.dispatch(Action::Roles(RoleInput::AddMembers)));
    app.apply(Event::RoleCandidates {
        server: "discord:10".into(),
        query: String::new(),
        members: vec![member("4")],
    });
    app.dispatch(Action::Roles(RoleInput::Pick("4".into())));
    role_action(app.dispatch(Action::Roles(RoleInput::AddPicked)));
    assert_eq!(stands(&app).1, 3);
    app.apply(refused("4", true));
    assert_eq!(stands(&app), before);

    // Another change brought the page anew before Discord refused.
    app.dispatch(Action::Roles(RoleInput::RemoveMember("2".into())));
    role_action(app.dispatch(Action::Roles(RoleInput::Confirm)));
    app.dispatch(Action::Roles(RoleInput::Create));
    let mut anew = roles();
    anew.roles[2].members = 2;
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Roles(anew)),
    });
    assert_eq!(stands(&app), (vec!["3".to_owned()], 2));
    app.apply(refused("2", false));
    assert_eq!(stands(&app), before, "listed again, counted once");
}

/// A role Discord made opens though the list after it never came.
#[test]
fn a_role_made_without_a_list_opens_among_those_known() {
    let mut app = roles_page();
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::Create))),
        RoleAction::Create
    ));
    app.apply(Event::Made {
        place: "discord:10".into(),
        made: Box::new(crate::chat::Made::Role(detail("50", "new role", 1, 0))),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && settings.error.is_none());
    let page = roles_of(&app);
    assert_eq!(page.open.as_ref().expect("the new role").id, "50");
    assert!(page.order.iter().any(|id| id == "50"));
    assert!(page.change().is_none(), "nothing left to save");
}

/// A new role opens as soon as it's made; the list that comes after brings
/// what else changed, over nothing written or heard since.
#[test]
fn a_new_role_opens_before_the_list_that_follows_it() {
    let mut app = roles_page();
    role_action(app.dispatch(Action::Roles(RoleInput::Create)));
    let told = |made| Event::Made {
        place: "discord:10".into(),
        made: Box::new(made),
    };
    let new = || detail("50", "new role", 1, 0);
    app.apply(told(crate::chat::Made::RoleFirst(new())));
    assert_eq!(roles_of(&app).open.as_ref().expect("opened").id, "50");
    app.dispatch(Action::Roles(RoleInput::Name("Crew".into())));
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && settings.changed());
    assert!(!settings.ready(), "Save waits for the list");
    assert!(app.dispatch(Action::SaveServerSettings).is_empty());

    // Helpers changes while the list, older than that, is on its way.
    app.apply(Event::ServerRoleChanged {
        server: "discord:10".into(),
        role: Box::new(detail("30", "Helping", 2, 0)),
    });
    let mut list = roles();
    list.roles.retain(|role| role.id != "40");
    list.roles[0].members = 7;
    list.roles.insert(2, new());
    list.open = Some("50".into());
    let answer = |list: ServerRoles| Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Roles,
        result: Ok(ServerSettingsPage::Roles(list)),
    };
    assert!(app.apply(answer(list)).is_empty(), "asked for once");
    let page = roles_of(&app);
    assert_eq!(page.open.as_ref().expect("still open").name, "Crew");
    assert_eq!(page.role("30").expect("Helpers").name, "Helping");
    assert!(page.role("40").is_none(), "deleted meanwhile");
    assert_eq!(page.role("20").expect("Mods").members, 7);
    assert!(app.state.server_settings.as_ref().unwrap().ready());

    // A list that comes with nothing waiting for it changes nothing.
    app.apply(answer(roles()));
    assert!(roles_of(&app).role("40").is_none());
}

/// Without that list the new role stands, and may be saved.
#[test]
fn a_new_role_whose_list_never_came_may_be_saved() {
    let mut app = roles_page();
    role_action(app.dispatch(Action::Roles(RoleInput::Create)));
    let new = || detail("50", "new role", 1, 0);
    for made in [
        crate::chat::Made::RoleFirst(new()),
        crate::chat::Made::RoleUnlisted("50".into()),
    ] {
        app.apply(Event::Made {
            place: "discord:10".into(),
            made: Box::new(made),
        });
        app.dispatch(Action::Roles(RoleInput::Name("Crew".into())));
    }
    assert_eq!(roles_of(&app).open.as_ref().expect("open").name, "Crew");
    assert!(app.state.server_settings.as_ref().unwrap().ready());
}

/// While a new role's list is on its way no other is made, copied or
/// deleted, and the list of one made before isn't taken for it.
#[test]
fn a_second_new_role_waits_for_the_first_ones_list() {
    let mut app = roles_page();
    role_action(app.dispatch(Action::Roles(RoleInput::Create)));
    app.apply(Event::Made {
        place: "discord:10".into(),
        made: Box::new(crate::chat::Made::RoleFirst(detail("50", "new role", 1, 0))),
    });
    for input in [
        RoleInput::Create,
        RoleInput::Duplicate("30".into()),
        RoleInput::Delete("30".into()),
        RoleInput::Confirm,
    ] {
        assert!(app.dispatch(Action::Roles(input)).is_empty());
    }
    let answer = |made: &str| {
        let mut list = roles();
        list.roles.insert(3, detail(made, "new role", 1, 0));
        list.open = Some(made.into());
        Event::ServerSettingsLoaded {
            server: "discord:10".into(),
            section: SettingsSection::Roles,
            result: Ok(ServerSettingsPage::Roles(list)),
        }
    };
    app.apply(answer("49"));
    assert!(roles_of(&app).role("50").is_some() && roles_of(&app).awaits_list());
    app.apply(answer("50"));
    assert!(!roles_of(&app).awaits_list());
    role_action(app.dispatch(Action::Roles(RoleInput::Create)));
}

/// That a new role's list won't come ends no save on another page.
#[test]
fn a_list_that_never_came_leaves_another_pages_save_alone() {
    let mut app = roles_page();
    role_action(app.dispatch(Action::Roles(RoleInput::Create)));
    let told = |made| Event::Made {
        place: "discord:10".into(),
        made: Box::new(made),
    };
    app.apply(told(crate::chat::Made::RoleFirst(detail(
        "50", "new role", 1, 0,
    ))));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Profile));
    loaded(&mut app, "Test");
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Name,
        text: "Renamed".into(),
    });
    saved(app.dispatch(Action::SaveServerSettings));
    app.apply(told(crate::chat::Made::RoleUnlisted("50".into())));
    assert!(app.state.server_settings.as_ref().unwrap().saving);
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Err("refused".into()),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving);
    assert_eq!(settings.error.as_deref(), Some("refused"));
}

/// A role held by more than Discord lists is searched whole.
#[test]
fn a_roles_member_search_reaches_those_not_listed() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Members)));
    let member = |id: &str, name: &str| RoleMember {
        id: id.into(),
        name: name.into(),
        username: None,
        avatar: String::new(),
    };
    app.apply(Event::RoleHolders {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![member("2", "Bob"), member("3", "Zoe")]),
        count: Some(250),
    });
    assert!(
        app.dispatch(Action::Roles(RoleInput::MemberSearch("z".into())))
            .is_empty(),
        "one character searches only those listed"
    );
    assert!(matches!(
        role_action(app.dispatch(Action::Roles(RoleInput::MemberSearch("zo".into())))),
        RoleAction::FindHolders { role, query } if role == "30" && query == "zo"
    ));
    assert_eq!(roles_of(&app).searching(), Some(Ok(())));
    let found = |query: &str, result| Event::RoleSearched {
        server: "discord:10".into(),
        role: "30".into(),
        query: query.into(),
        result,
    };
    app.apply(found("old", Ok(vec![member("9", "Old")])));
    assert_eq!(roles_of(&app).shown_members().len(), 1, "typed over since");
    app.apply(found("zo", Err("no".into())));
    assert_eq!(roles_of(&app).searching(), Some(Err("no")));
    // Try Again sends the same search.
    app.dispatch(Action::Roles(RoleInput::MemberSearch("zo".into())));
    app.apply(found(
        "zo",
        Ok(vec![member("3", "Zoe"), member("8", "Zora")]),
    ));
    let shown: Vec<&str> = roles_of(&app)
        .shown_members()
        .iter()
        .map(|member| member.id.as_str())
        .collect();
    assert_eq!(shown, ["3", "8"], "each once");
    assert_eq!(roles_of(&app).searching(), None);
}

/// A category's channels stay together, whatever their positions.
#[test]
fn channels_to_pick_are_in_the_sidebars_order() {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_channel(&serde_json::json!(
            {"id": "5", "type": 4, "name": "Later", "position": 1}));
        server.put_channel(&serde_json::json!(
            {"id": "21", "type": 0, "name": "first", "position": 0, "parent_id": "5"}));
    });
    let names: Vec<String> = app
        .settings_channels("discord:10", false)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(names, ["general", "news", "memes", "first"]);
}

/// What was typed while the members were on their way is searched as they
/// come, and those listed whom Discord found by their id show.
#[test]
fn a_roles_member_search_written_early_is_sent_as_the_members_come() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app.dispatch(Action::Roles(RoleInput::Tab(RoleTab::Members)));
    assert!(
        app.dispatch(Action::Roles(RoleInput::MemberSearch("1002".into())))
            .is_empty(),
        "nothing listed yet"
    );
    let member = |id: &str, name: &str| RoleMember {
        id: id.into(),
        name: name.into(),
        username: None,
        avatar: String::new(),
    };
    let holders = || Event::RoleHolders {
        server: "discord:10".into(),
        role: "30".into(),
        result: Ok(vec![member("1002", "Bob"), member("3", "Zoe")]),
        count: Some(250),
    };
    assert!(matches!(
        role_action(app.apply(holders())),
        RoleAction::FindHolders { role, query } if role == "30" && query == "1002"
    ));
    assert!(app.apply(holders()).is_empty(), "asked once");
    app.apply(Event::RoleSearched {
        server: "discord:10".into(),
        role: "30".into(),
        query: "1002".into(),
        result: Ok(vec![member("1002", "Bob")]),
    });
    let shown: Vec<&str> = roles_of(&app)
        .shown_members()
        .iter()
        .map(|member| member.id.as_str())
        .collect();
    assert_eq!(shown, ["1002"]);
}

/// An icon still being read holds a new role back, as an unsaved change
/// does: it was for the role open.
#[test]
fn a_role_isnt_made_while_an_icon_is_read() {
    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    let settings = app.state.server_settings.as_mut().unwrap();
    settings.reading = Some((ServerPicture::RoleIcon, "icon.png".into()));
    let nudge = settings.nudge;
    assert!(
        app.dispatch(Action::Roles(RoleInput::Create)).is_empty()
            && app
                .dispatch(Action::Roles(RoleInput::Duplicate("30".into())))
                .is_empty()
    );
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving && settings.nudge == nudge + 2);
}

#[test]
fn integrations_list_the_apps_with_manage_server() {
    use backcord_discord::ready::permission;
    let open = |app: &mut Application| {
        app.state.discord_online = true;
        app.dispatch(Action::OpenServerSettings("discord:10".into()));
        app.dispatch(Action::ServerSettingsSection(SettingsSection::Webhooks));
        app.apply(Event::ServerSettingsLoaded {
            server: "discord:10".into(),
            section: SettingsSection::Webhooks,
            result: Ok(ServerSettingsPage::Webhooks(vec![])),
        })
    };
    // Webhooks alone: no apps asked for.
    let mut app = discord_server();
    grant_mods(&mut app, permission::MANAGE_WEBHOOKS);
    assert!(open(&mut app).is_empty());
    // With Manage Server, Bots and Apps' list follows.
    let mut app = discord_server();
    grant_mods(
        &mut app,
        permission::MANAGE_WEBHOOKS | permission::MANAGE_GUILD,
    );
    assert!(matches!(
        open(&mut app).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::Webhooks {
                action: crate::chat::WebhooksAction::LoadApps,
                ..
            }
        ))]
    ));
    app.apply(Event::ServerAppsLoaded {
        server: "discord:10".into(),
        result: Ok(vec![crate::chat::ServerApp {
            id: "5".into(),
            name: "Status Bot".into(),
            ..Default::default()
        }]),
    });
    let Some(SettingsPage::Webhooks(page)) = &app.state.server_settings.as_ref().unwrap().page
    else {
        panic!("Integrations");
    };
    assert_eq!(page.apps.as_ref().map(Vec::len), Some(1));
}

#[test]
fn safety_setup_names_everyones_risky_permissions() {
    use backcord_discord::ready::permission;
    let mut app = managing();
    assert!(app.everyone_risks("discord:10").is_empty());
    change_server(&mut app, |server| {
        let risky = permission::KICK_MEMBERS | permission::MENTION_EVERYONE;
        let bits = permission::VIEW_CHANNEL | risky;
        server.put_role(&serde_json::json!({
            "id": "10", "name": "@everyone", "position": 0, "permissions": bits.to_string(),
        }));
    });
    assert_eq!(
        app.everyone_risks("discord:10"),
        [
            "Kick, Approve, and Reject Members",
            "Mention @everyone, @here, and All Roles"
        ],
        "not View Channels"
    );
}

#[test]
fn onboarding_counts_the_channels_everyone_sees_and_may_send_in() {
    use crate::chat::{OnboardingOption, OnboardingPrompt, OnboardingSetup};
    let mut app = managing();
    // The answer gives one channel more, and one that's a default already.
    let mut setup = OnboardingSetup {
        default_channels: vec!["11".into(), "12".into(), "404".into()],
        prompts: vec![OnboardingPrompt {
            options: vec![OnboardingOption {
                channels: vec!["11".into(), "13".into()],
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let reach =
        |app: &Application, setup: &OnboardingSetup| app.onboarding_reach("discord:10", setup);
    assert_eq!(reach(&app, &setup), (2, 1), "nobody writes in #news");
    setup.mode = 1;
    assert_eq!(reach(&app, &setup), (3, 2), "with the answers'");
    change_server(&mut app, |server| {
        let hidden = backcord_discord::ready::permission::VIEW_CHANNEL.to_string();
        server.put_channel(&serde_json::json!({
            "id": "13", "type": 0, "name": "memes", "position": 2, "parent_id": "4",
            "permission_overwrites": [{"id": "10", "type": 0, "allow": "0", "deny": hidden}],
        }));
    });
    assert_eq!(reach(&app, &setup), (2, 1), "a private one doesn't count");
}

#[test]
fn an_app_opens_to_its_commands_and_saves_who_may_use_one() {
    use crate::application::{CommandInput, WebhookInput};
    use crate::chat::{AppCommand, AppCommands, CommandOverwrite, ServerApp, WebhooksAction};
    use backcord_discord::ready::permission;
    let open_app = |held: u64| {
        let mut app = discord_server();
        grant_mods(&mut app, held);
        app.state.discord_online = true;
        app.dispatch(Action::OpenServerSettings("discord:10".into()));
        app.dispatch(Action::ServerSettingsSection(SettingsSection::Webhooks));
        app.apply(Event::ServerSettingsLoaded {
            server: "discord:10".into(),
            section: SettingsSection::Webhooks,
            result: Ok(ServerSettingsPage::Webhooks(vec![])),
        });
        app.apply(Event::ServerAppsLoaded {
            server: "discord:10".into(),
            result: Ok(vec![ServerApp {
                id: "5".into(),
                application: "9".into(),
                name: "Status Bot".into(),
                ..Default::default()
            }]),
        });
        let effects = app.dispatch(Action::Webhooks(WebhookInput::OpenApp("5".into())));
        (app, effects)
    };
    let (mut app, effects) =
        open_app(permission::MANAGE_GUILD | permission::MANAGE_WEBHOOKS | permission::MANAGE_ROLES);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Webhooks {
            action: WebhooksAction::LoadCommands(application),
            ..
        }))] if application == "9"
    ));
    let again = || Action::Webhooks(WebhookInput::Command(CommandInput::Reload));
    assert!(app.dispatch(again()).is_empty(), "they're on their way");
    app.apply(Event::AppCommandsLoaded {
        server: "discord:10".into(),
        app: "9".into(),
        result: Err("Discord didn't send the command permissions: refused".into()),
    });
    let effects = app.dispatch(again());
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Webhooks {
                action: WebhooksAction::LoadCommands(application),
                ..
            }))] if application == "9"
        ),
        "Try Again asks again"
    );
    assert!(app.dispatch(again()).is_empty(), "once");
    app.apply(Event::AppCommandsLoaded {
        server: "discord:10".into(),
        app: "9".into(),
        result: Ok(AppCommands {
            commands: vec![AppCommand {
                id: "90".into(),
                name: "ping".into(),
                ..Default::default()
            }],
            roles: vec![("30".into(), "Moderators".into(), 1)],
            ..Default::default()
        }),
    });
    app.dispatch(Action::Webhooks(WebhookInput::Command(CommandInput::Open(
        "90".into(),
    ))));
    app.dispatch(Action::Webhooks(WebhookInput::Command(CommandInput::Add(
        false,
    ))));
    app.dispatch(Action::Webhooks(WebhookInput::Command(CommandInput::Pick(
        "30".into(),
    ))));
    app.dispatch(Action::Webhooks(WebhookInput::Command(
        CommandInput::AddDone,
    )));
    let effects = app.dispatch(Action::Webhooks(WebhookInput::Command(CommandInput::Save)));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Webhooks {
            action: WebhooksAction::SaveCommandPermissions { app, command, overwrites },
            ..
        }))] if app == "9" && command == "90"
            && *overwrites == [CommandOverwrite { id: "30".into(), kind: 1, allowed: true }]
    ));
}

#[test]
fn server_tag_shows_where_boosts_unlock_it_and_saves_the_tag_whole() {
    use crate::application::SettingsPage;
    use crate::chat::{TagChange, TagSettings};
    let mut app = managing();
    app.state.discord_online = true;
    assert!(
        !app.settings_sections("discord:10")
            .contains(&SettingsSection::ServerTag)
    );
    change_server(&mut app, |server| server.guild_tags = true);
    let sections = app.settings_sections("discord:10");
    assert_eq!(
        sections[..3],
        [
            SettingsSection::Profile,
            SettingsSection::ServerTag,
            SettingsSection::Engagement
        ],
        "after Server Profile, as Discord's sidebar has it"
    );
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::ServerTag));
    let packs = vec!["GUILD_TAGS_BADGE_PACK_PETS".to_owned()];
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::ServerTag,
        result: Ok(ServerSettingsPage::Tag(TagSettings {
            packs: packs.clone(),
            ..Default::default()
        })),
    });
    app.dispatch(Action::ToggleServerSetting(SettingsToggle::ServerTag));
    app.dispatch(Action::WriteServerSetting {
        field: SettingsText::Tag,
        text: "CREW".into(),
    });
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::TagBadge(22)));
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::TagColors(3)));
    let change = saved(app.dispatch(Action::SaveServerSettings));
    let ServerSettingsChange::Tag(Some(tag)) = change else {
        panic!("a tag");
    };
    assert_eq!(
        tag,
        TagChange {
            tag: "CREW".into(),
            badge: 22,
            primary: Some("#32a070".into()),
            secondary: Some("#57b59e".into()),
        }
    );
    // Discord's answer leaves the packs out; the page keeps them.
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Tag(TagSettings {
            tag: Some("CREW".into()),
            badge: 22,
            primary: Some("#32a070".into()),
            secondary: Some("#57b59e".into()),
            ..Default::default()
        })),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    let Some(SettingsPage::ServerTag(page)) = &settings.page else {
        panic!("Server Tag");
    };
    assert_eq!(page.original.packs, packs);
    assert!(!settings.changed());
}

/// Adopt Tag puts the tag Discord has on this account's profile, once until
/// Discord answers, then reads the profile again.
#[test]
fn a_servers_own_tag_is_adopted_from_its_settings() {
    use crate::application::SettingsPage;
    use crate::chat::TagSettings;
    let mut app = managing();
    app.state.discord_online = true;
    change_server(&mut app, |server| server.guild_tags = true);
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::ServerTag));
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::ServerTag,
        result: Ok(ServerSettingsPage::Tag(TagSettings {
            tag: Some("CREW".into()),
            badge: 6,
            ..Default::default()
        })),
    });
    let adopt =
        |app: &mut Application| app.dispatch(Action::ChooseServerSetting(SettingsChoice::AdoptTag));
    let effects = adopt(&mut app);
    let [
        Effect::Backend(Command::Discord(DiscordCommand::SaveProfile {
            server: None,
            change,
        })),
    ] = effects.as_slice()
    else {
        panic!("one save of the main profile");
    };
    assert_eq!(change.primary_server, Some(Some("10".to_owned())));
    assert!(adopt(&mut app).is_empty(), "one at a time");
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Err("No.".into()),
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::OwnProfile {
            server: None
        }))
    )));
    let settings = app.state.server_settings.as_ref().unwrap();
    let Some(SettingsPage::ServerTag(page)) = &settings.page else {
        panic!("Server Tag");
    };
    assert!(!page.adopting);
    assert_eq!(page.adopt_error.as_deref(), Some("No."));
    assert!(!settings.changed(), "the server's own tag is as it was");
}

#[test]
fn official_messages_is_for_a_verified_server_and_saves_its_colour() {
    use crate::application::SettingsPage;
    let mut app = managing();
    app.state.discord_online = true;
    assert!(
        !app.settings_sections("discord:10")
            .contains(&SettingsSection::Official)
    );
    assert_eq!(app.official_color("discord:10"), Some(0x34_98_db));
    change_server(&mut app, |server| server.verified = true);
    assert!(
        app.settings_sections("discord:10")
            .contains(&SettingsSection::Official)
    );
    app.dispatch(Action::OpenServerSettings("discord:10".into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Official));
    app.apply(Event::ServerSettingsLoaded {
        server: "discord:10".into(),
        section: SettingsSection::Official,
        result: Ok(ServerSettingsPage::Guild(Default::default())),
    });
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::OfficialColor(
        Some(0xe0_30_30),
    )));
    let change = saved(app.dispatch(Action::SaveServerSettings));
    assert!(matches!(
        change,
        ServerSettingsChange::OfficialColor(Some(0xe0_30_30))
    ));
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(
        matches!(&settings.page, Some(SettingsPage::Official(page)) if page.shown() == 0xe0_30_30)
    );
}

/// Who loses what: Discord is asked only on the click, the answer shows
/// only for what was asked, and nothing is saved or held back by it.
#[test]
fn who_loses_what_is_asked_on_the_click_and_answered_for_it_alone() {
    use crate::chat::{RoleCheck, RoleCheckAsk};

    let mut app = roles_page();
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    let page = roles_of(&app);
    assert!(page.permissions_ask().is_none(), "nothing changed yet");
    let was = page.role("30").expect("the role").permissions;
    let Some(SettingsPage::Roles(page)) = app
        .state
        .server_settings
        .as_mut()
        .and_then(|settings| settings.page.as_mut())
    else {
        panic!("Roles");
    };
    page.open.as_mut().expect("the draft").permissions = was ^ 2;
    let ask = page.permissions_ask().expect("a change");
    assert_eq!(
        ask,
        RoleCheckAsk::Permissions {
            role: "30".into(),
            permissions: was ^ 2
        }
    );
    let check = |ask: &RoleCheckAsk| Action::Roles(RoleInput::Check(Some(ask.clone())));
    assert!(matches!(
        role_action(app.dispatch(check(&ask))),
        RoleAction::Check(asked) if asked == ask
    ));
    let answered = |app: &Application| {
        let settings = app.state.server_settings.as_ref().expect("open");
        settings
            .role_check
            .as_ref()
            .map(|panel| panel.result.is_some())
    };
    assert_eq!(answered(&app), Some(false));
    let answer = |ask: RoleCheckAsk| Event::RoleChecked {
        server: "discord:10".into(),
        ask,
        result: Ok(Box::new(RoleCheck::default())),
    };
    app.apply(answer(RoleCheckAsk::Delete("30".into())));
    assert_eq!(answered(&app), Some(false), "another question's");
    app.apply(answer(ask));
    assert_eq!(answered(&app), Some(true));
    let changed = app.state.server_settings.as_ref().unwrap().change();
    assert!(changed.is_some(), "the draft can be saved all the same");
    app.dispatch(Action::Roles(RoleInput::Check(None)));
    assert_eq!(answered(&app), None);
}

/// The answer to a save made before the settings were closed blanked the
/// page opened since, whose own save is still on its way.
#[test]
fn a_late_answer_for_another_page_leaves_the_one_open() {
    let mut app = guild_page(SettingsSection::Engagement, GuildSettings::default());
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
        1,
    )));
    assert_eq!(app.dispatch(Action::SaveServerSettings).len(), 1);
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Ok(ServerSettingsPage::Profile(profile("Test"))),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(settings.page.is_some() && settings.saving);
}

/// The settings closed with a save on its way, and opened again: its answer
/// was taken for the next save's, whose own was then ignored.
#[test]
fn a_save_left_behind_answers_for_no_later_one() {
    let mut app = guild_page(SettingsSection::Engagement, GuildSettings::default());
    let choose = |app: &mut Application, choice| {
        app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
            choice,
        )));
        assert_eq!(app.dispatch(Action::SaveServerSettings).len(), 1);
    };
    let answer = |app: &mut Application, error: &str| {
        app.apply(Event::ServerSettingsSaved {
            server: "discord:10".into(),
            result: Err(error.into()),
        });
    };
    choose(&mut app, 1);
    for _ in 0..3 {
        app.dispatch(Action::CloseServerSettings);
    }
    assert!(app.state.server_settings.is_none());
    open_guild_page(
        &mut app,
        SettingsSection::Engagement,
        GuildSettings::default(),
    );
    choose(&mut app, 1);
    answer(&mut app, "the first's");
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(settings.saving && settings.error.is_none());
    answer(&mut app, "its own");
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving);
    assert_eq!(settings.error.as_deref(), Some("its own"));
}

/// A role made says so otherwise than a save: left behind, it took the next
/// save's answer for its own.
#[test]
fn a_role_left_in_the_making_answers_for_no_save() {
    let role = crate::chat::RoleDetail {
        id: "77".into(),
        ..Default::default()
    };
    let mut app = guild_page(SettingsSection::Engagement, GuildSettings::default());
    app.state.server_settings.as_mut().unwrap().saving = true;
    for _ in 0..3 {
        app.dispatch(Action::CloseServerSettings);
    }
    assert!(app.state.server_settings.is_none());
    open_guild_page(
        &mut app,
        SettingsSection::Engagement,
        GuildSettings::default(),
    );
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Notifications(
        1,
    )));
    assert_eq!(app.dispatch(Action::SaveServerSettings).len(), 1);
    app.role_made("discord:10", role, true);
    assert!(app.state.server_settings.as_ref().unwrap().saving);
    app.apply(Event::ServerSettingsSaved {
        server: "discord:10".into(),
        result: Err("its own".into()),
    });
    let settings = app.state.server_settings.as_ref().unwrap();
    assert!(!settings.saving);
    assert_eq!(settings.error.as_deref(), Some("its own"));
}
