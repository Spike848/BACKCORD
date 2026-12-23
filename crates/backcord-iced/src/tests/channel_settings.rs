//! A Discord channel's settings: opened from the channel's menu over the
//! window, Overview holding its draft until Reset, Permissions' @everyone
//! three ways each, locked where this account can't, and Delete Channel
//! closing them to ask.

use backcord_core::{
    application::{ChannelInput, ChannelSection, OverwriteState},
    backcord_discord::ready::permission,
    chat::{ChannelSettings, Event},
};
use iced::{
    Point,
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, server::discord_server, shows};
use crate::app::{App, Message};

/// #general's room id.
const GENERAL: &str = "discord:10:11";

/// The channel's menu, as a right click on its row opens it, and Edit
/// channel chosen from it.
pub(super) fn open(app: &mut App) {
    let _ = crate::place_menus::open_place_menu(app, GENERAL, Point::new(120.0, 100.0), false);
    crate::menu_folds::unfold_all(app);
    interact(app, |ui| {
        ui.click("Edit channel").expect("Edit channel");
    });
}

fn input(app: &mut App, input: ChannelInput) {
    let _ = app.update(Message::ChannelSettings(
        crate::channel_settings::Event::Input(input),
    ));
}

#[test]
fn channel_settings_cover_the_window_with_overview_and_permissions() {
    let (mut app, _folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_ROLES,
        |_, _| {},
    );
    open(&mut app);
    let core = app.client.state().channel_settings.as_ref().expect("open");
    assert_eq!(core.section, ChannelSection::Overview);
    for row in [
        "#GENERAL",
        "Overview",
        "Permissions",
        "Delete Channel",
        "Loading...",
    ] {
        assert!(shows(&app, row), "{row}");
    }

    app.client.apply(Event::ChannelLoaded {
        room: GENERAL.into(),
        result: Ok(ChannelSettings {
            name: "general".into(),
            topic: "Say hi".into(),
            slowmode: 300,
            nsfw: true,
            announcement: Some(false),
            archive_after: 1440,
            ..Default::default()
        }),
    });
    let _ = app.sync();
    assert!(!shows(&app, "Loading..."));
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1400.0);
    for words in [
        "HIDE AFTER INACTIVITY",
        "24 Hours",
        "CHANNEL TOPIC",
        "SLOWMODE",
        "5 minutes",
        "CONTENT VISIBILITY",
        "Spoiler Channel",
        "Age-Restricted Channel",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let topic = |app: &App| {
        let core = app.client.state().channel_settings.as_ref().unwrap();
        core.overview.as_ref().unwrap().1.topic.clone()
    };
    assert!(!shows(&app, "Save Changes"));

    // Typing shows the bar, and another page waits for it.
    interact(&mut app, |ui| {
        ui.click(Id::new("channel-topic"))
            .expect("the topic's field");
        ui.typewrite("!");
    });
    assert!(shows(&app, "Save Changes") && topic(&app).contains('!'));
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("Permissions");
    });
    let core = app.client.state().channel_settings.as_ref().unwrap();
    assert_eq!((core.section, core.nudge), (ChannelSection::Overview, 1));
    interact(&mut app, |ui| {
        ui.click("Reset").expect("Reset");
    });
    assert!(topic(&app) == "Say hi" && !shows(&app, "Save Changes"));

    // Permissions: @everyone's, three ways each, locked where she can't.
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("Permissions");
    });
    for words in [
        "Channel Permissions",
        "ROLES/MEMBERS",
        "@everyone",
        "GENERAL CHANNEL PERMISSIONS",
        "View Channel",
        "Permissions synced with category: Talk",
        "Private Channel",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Remove @everyone"), "@everyone stays");
    let rules = app.client.app.overwrite_rules(GENERAL);
    assert!(!rules.locked(permission::VIEW_CHANNEL.trailing_zeros()));
    assert!(rules.locked(permission::MANAGE_WEBHOOKS.trailing_zeros()));
    let send = permission::SEND_MESSAGES.trailing_zeros();
    input(&mut app, ChannelInput::Set(send, OverwriteState::Allow));
    assert!(shows(&app, "Save Changes"));
    interact(&mut app, |ui| {
        ui.click("Reset").expect("Reset");
    });
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(app.client.state().channel_settings.is_none());
    assert!(!app.channel_screen.is_open(), "let go of with the core's");

    // Delete Channel, last in the sidebar, closes them and asks.
    open(&mut app);
    interact(&mut app, |ui| {
        ui.click("Delete Channel").expect("Delete Channel");
    });
    assert!(app.client.state().channel_settings.is_none());
    assert!(app.client.state().channel_dialog.is_some(), "asks");
}

#[test]
fn a_forums_overview_has_what_its_posts_start_with() {
    use backcord_core::chat::{ForumDefaults, PickedEmoji, ShownEmoji};
    let (mut app, _folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_ROLES,
        |_, _| {},
    );
    open(&mut app);
    let loaded = |media: bool| Event::ChannelLoaded {
        room: GENERAL.into(),
        result: Ok(ChannelSettings {
            name: "ideas".into(),
            forum: Some(ForumDefaults {
                media,
                gallery: media,
                reaction: Some(PickedEmoji {
                    id: None,
                    name: "👍".into(),
                    shown: ShownEmoji {
                        text: "👍".into(),
                        picture: None,
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
    };
    app.client.apply(loaded(false));
    let _ = app.sync();
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2200.0);
    for words in [
        "POST GUIDELINES",
        "SLOWMODE IN NEW POSTS",
        "DEFAULT REACTION",
        "Choose Emoji",
        "Require tags on posts",
        "DEFAULT SORT ORDER",
        "DEFAULT LAYOUT",
        "HIDE AFTER INACTIVITY",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "CHANNEL TOPIC") && !shows(&app, "Save Changes"));
    interact(&mut app, |ui| {
        ui.click("Creation Date").expect("Creation Date");
    });
    interact(&mut app, |ui| {
        ui.click("Remove").expect("Remove");
    });
    assert!(shows(&app, "Save Changes") && !shows(&app, "Remove"));
    let core = app.client.state().channel_settings.as_ref().unwrap();
    let forum = core.overview.as_ref().unwrap().1.forum.as_ref().unwrap();
    assert!(forum.by_creation && forum.reaction.is_none());
}

#[test]
fn a_voice_channels_overview_sets_its_limit_bitrate_quality_and_region() {
    use backcord_core::{application::Action, chat::VoiceRegion};
    let (mut app, _folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_ROLES,
        |_, _| {},
    );
    let lounge = "discord:10:14";
    app.client
        .dispatch(Action::OpenChannelSettings(lounge.into()));
    app.client.apply(Event::ChannelLoaded {
        room: lounge.into(),
        result: Ok(ChannelSettings {
            name: "Lounge".into(),
            bitrate: 64_000,
            video_quality: 1,
            ..Default::default()
        }),
    });
    app.client.apply(Event::VoiceRegions {
        server: "discord:10".into(),
        regions: vec![VoiceRegion {
            id: "milan".into(),
            name: "Milan".into(),
        }],
    });
    let _ = app.sync();
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1800.0);
    for words in [
        "SLOWMODE",
        "CONTENT VISIBILITY",
        "USER LIMIT",
        "No Limit",
        "BITRATE",
        "64kbps",
        "VIDEO QUALITY",
        "720p",
        "REGION OVERRIDE",
        "Automatic",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Announcement Channel"), "a voice channel's");
    interact(&mut app, |ui| {
        ui.click("Automatic").expect("Region Override");
    });
    interact(&mut app, |ui| {
        ui.click("Milan").expect("Milan");
    });
    interact(&mut app, |ui| {
        ui.click("720p").expect("720p");
    });
    input(&mut app, ChannelInput::UserLimit(5));
    assert!(shows(&app, "5 users") && shows(&app, "Save Changes"));
    let draft = &app.client.state().channel_settings.as_ref().unwrap();
    let draft = &draft.overview.as_ref().unwrap().1;
    assert_eq!(
        (
            draft.region.as_deref(),
            draft.video_quality,
            draft.user_limit
        ),
        (Some("milan"), 2, 5)
    );
}

#[test]
fn a_channels_invites_and_webhooks_have_tabs_of_their_own() {
    use backcord_core::chat::{Command, DiscordCommand, RoleMember, ServerInvite};
    let (mut app, _folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_WEBHOOKS,
        |_, _| {},
    );
    open(&mut app);
    let sent = |app: &mut App| -> Vec<String> {
        std::mem::take(&mut app.client.sent)
            .into_iter()
            .filter_map(|command| match command {
                Command::Discord(DiscordCommand::ChannelInvites { room, revoke }) => {
                    Some(format!("invites {room} {revoke:?}"))
                }
                Command::Discord(DiscordCommand::ChannelWebhooks { room, action }) => {
                    Some(format!("webhooks {room} {}", action.is_some()))
                }
                _ => None,
            })
            .collect()
    };
    let _ = sent(&mut app);
    interact(&mut app, |ui| {
        ui.click("Invites").expect("Invites");
    });
    assert_eq!(sent(&mut app), [format!("invites {GENERAL} None")]);
    assert!(shows(&app, "Loading..."));
    app.client.apply(Event::ChannelInvitesLoaded {
        room: GENERAL.into(),
        result: Ok(vec![ServerInvite {
            code: "abc".into(),
            inviter: Some(RoleMember {
                id: "2".into(),
                name: "BOB".into(),
                username: Some("bob".into()),
                avatar: String::new(),
            }),
            channel: "#general".into(),
            uses: 1,
            max_uses: 5,
            expires: None,
            roles: vec![],
            bypass: false,
        }]),
    });
    let _ = app.sync();
    for words in [
        "Here's a list of all active invite links. You can revoke any one.",
        "bob",
        "abc",
        "1/5",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    input(&mut app, ChannelInput::Revoke("abc".into()));
    assert_eq!(sent(&mut app), [format!("invites {GENERAL} Some(\"abc\")")]);

    interact(&mut app, |ui| {
        ui.click("Integrations").expect("Integrations");
    });
    assert_eq!(sent(&mut app), [format!("webhooks {GENERAL} false")]);
    app.client.apply(Event::ChannelWebhooksLoaded {
        room: GENERAL.into(),
        result: Ok(vec![]),
    });
    let _ = app.sync();
    assert!(shows(&app, "Create Webhook") && shows(&app, "You have no webhooks!"));
}

#[test]
fn invites_that_didnt_load_offer_try_again_not_an_empty_list() {
    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |_, _| {});
    open(&mut app);
    interact(&mut app, |ui| {
        ui.click("Invites").expect("Invites");
    });
    app.client.apply(Event::ChannelInvitesLoaded {
        room: GENERAL.into(),
        result: Err("Discord is busy".into()),
    });
    let _ = app.sync();
    assert!(shows(&app, "Discord is busy") && shows(&app, "Try Again"));
    assert!(!shows(&app, "NO ACTIVE INVITE LINKS"));
    interact(&mut app, |ui| {
        ui.click("Try Again").expect("Try Again");
    });
    assert!(shows(&app, "Loading..."));
}

#[test]
fn channel_settings_keep_their_sidebar_while_discord_is_away() {
    let (mut app, _folder) = discord_server(
        permission::MANAGE_CHANNELS | permission::MANAGE_ROLES,
        |_, _| {},
    );
    open(&mut app);
    assert!(shows(&app, "Permissions"));
    super::change(&mut app, |state| state.discord_online = false);
    assert!(app.client.state().channel_settings.is_some(), "still open");
    for row in ["#GENERAL", "Overview", "Permissions", "Delete Channel"] {
        assert!(shows(&app, row), "{row} while Discord is away");
    }
    super::change(&mut app, |state| state.discord_online = true);
    assert!(shows(&app, "Permissions"));
}
