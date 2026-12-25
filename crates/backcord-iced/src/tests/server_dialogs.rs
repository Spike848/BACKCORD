//! The dialogs a server's and a channel's menus open: the invite link with
//! how long it lasts, making and deleting channels, a voice channel's
//! status, which its row offers too, leaving a server or group in red, and
//! Join a Server, which a clicked invite link opens too.

use std::sync::Arc;

use backcord_core::{
    application::{ChannelAsk, ChannelDialog, InviteDialog, JoinDialog},
    backcord_discord::{
        ready::permission,
        service::{Conversation, Snapshot, Status},
    },
    chat::{ChannelKind, ChannelSettings, Event, InvitePreview},
};
use iced::{
    Point,
    keyboard::{Key, key},
    widget::Id,
};

use iced_test::simulator::click;

use super::{change, interact, last, server::discord_server, shows};
use crate::app::{App, Message};

const SERVER: &str = "discord:10";

fn press(app: &mut App, named: key::Named) {
    let _ = app.update(Message::Key(Key::Named(named), Default::default()));
}

/// The menu of `place`, and `row` chosen from it.
fn choose(app: &mut App, place: &str, header: bool, row: &str) {
    let _ = crate::place_menus::open_place_menu(app, place, Point::new(120.0, 100.0), header);
    crate::menu_folds::unfold_all(app);
    interact(app, |ui| {
        ui.click(row).unwrap_or_else(|_| panic!("{row}"));
    });
}

#[test]
fn the_invite_dialog_shows_its_link_and_how_long_it_lasts() {
    use backcord_core::application::InvitePerson;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let person = |id: &str, name: &str, friend: bool| InvitePerson {
        id: id.into(),
        name: name.into(),
        username: Some(format!("{}_", name.to_lowercase())),
        avatar: None,
        friend,
    };
    let invite = InviteDialog {
        server: "Test".into(),
        room: "discord:10:14".into(),
        channel: "Lounge".into(),
        voice: true,
        max_age: 43_200,
        max_uses: 25,
        making: true,
        people: vec![person("3", "Cara", true), person("4", "Dev", false)],
        ..InviteDialog::default()
    };
    let show =
        |app: &mut App, invite: InviteDialog| change(app, |state| state.invite = Some(invite));
    show(&mut app, invite.clone());
    for words in [
        "Invite friends to Test",
        "Recipients will land in Lounge",
        "FRIENDS",
        "Cara",
        "SERVER MEMBERS",
        "Dev",
        "Or, send a server invite link to a friend",
        "Making a link...",
        "Edit invite link.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Your invite link"), "no note before the link");

    // The search finds by name or username.
    interact(&mut app, |ui| {
        ui.click(Id::new("invite-search")).expect("the search");
        ui.typewrite("dev");
    });
    assert!(shows(&app, "Dev") && !shows(&app, "Cara"));

    // Invite sends them the link, once.
    interact(&mut app, |ui| {
        ui.click("Invite").expect("Invite");
    });
    let asked = app.client.state().invite.clone().expect("open");
    assert_eq!(asked.sending, ["4"]);

    // Its choices start from the link's, and others chosen stay while the
    // dialog is open.
    interact(&mut app, |ui| {
        ui.click("Edit invite link.").expect("Edit invite link.");
    });
    assert!(shows(&app, "Invite link settings"));
    // A voice channel's may invite a guest.
    assert!(shows(
        &app,
        "Guests are automatically kicked when they leave the voice channel. They cannot see other channels in the server."
    ));
    interact(&mut app, |ui| {
        ui.click("Never").expect("Never");
        ui.click("100").expect("100");
        ui.click("Invite a Guest").expect("Invite a Guest");
    });
    show(
        &mut app,
        InviteDialog {
            link: Some("https://discord.gg/abc".into()),
            making: false,
            ..invite.clone()
        },
    );
    interact(&mut app, |ui| {
        ui.click("Generate a new link")
            .expect("Generate a new link");
    });
    let asked = app.client.state().invite.clone().expect("open");
    assert_eq!(
        (asked.max_age, asked.max_uses, asked.guest),
        (0, 100, true),
        "{asked:?}"
    );
    // Back to the people, and the link once made.
    assert!(shows(&app, "Making a link...") && shows(&app, "Dev"));
    show(
        &mut app,
        InviteDialog {
            link: Some("https://discord.gg/abc".into()),
            making: false,
            ..invite.clone()
        },
    );
    assert!(shows(&app, "https://discord.gg/abc"));
    assert!(shows(
        &app,
        "Your invite link expires in 12 hours and works 25 times."
    ));

    show(
        &mut app,
        InviteDialog {
            max_age: 0,
            max_uses: 1,
            channel: "general".into(),
            voice: false,
            link: Some("https://discord.gg/abc".into()),
            making: false,
            sent: vec!["4".into()],
            ..invite
        },
    );
    assert!(shows(
        &app,
        "Your invite link never expires and works once."
    ));
    assert!(shows(&app, "Recipients will land in #general"));
    assert!(shows(&app, "Sent"), "Dev's went");
    interact(&mut app, |ui| {
        ui.click("Copy").expect("Copy");
    });
    assert!(shows(&app, "Copied"));
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().invite.is_none());
    assert!(!shows(&app, "Invite friends to Test"));
}

#[test]
fn channel_menus_and_their_dialog_make_change_and_delete_channels() {
    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |_, _| {});
    choose(&mut app, SERVER, true, "Create channel");
    for words in ["Create channel", "In Test", "CHANNEL TYPE", "CHANNEL NAME"] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click(Id::new("channel-name")).expect("the name's field");
        ui.typewrite("plans");
        ui.click("Voice").expect("Voice");
    });
    assert!(shows(&app, "plans"));
    // The last "Create channel" is the button, after the title.
    interact(&mut app, |ui| {
        let button = last(ui, "Create channel");
        ui.point_at(button);
        ui.simulate(click());
    });
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert!(dialog.saving || dialog.error.is_some(), "{dialog:?}");
    assert_eq!(dialog.kind, ChannelKind::Voice);
    // It closes once Discord answered.
    app.client.apply(Event::ChannelSaved(Err("no".into())));
    let _ = app.sync();
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().channel_dialog.is_none());

    // A category's is named, without the kinds.
    choose(&mut app, SERVER, true, "Create category");
    assert!(shows(&app, "CATEGORY NAME") && !shows(&app, "CHANNEL TYPE"));
    press(&mut app, key::Named::Escape);

    // A copy starts from its channel's name.
    choose(&mut app, "discord:10:11", false, "Duplicate channel");
    assert!(shows(
        &app,
        "A copy of #general, with its settings and permissions, in the same category."
    ));
    press(&mut app, key::Named::Escape);

    change(&mut app, |state| {
        state.channel_dialog = Some(ChannelDialog {
            ask: ChannelAsk::Delete("discord:10:4".into()),
            server: SERVER.into(),
            server_name: "Test".into(),
            name: "Talk".into(),
            kind: ChannelKind::Category,
            settings: Some(ChannelSettings::default()),
            saving: false,
            error: None,
            icon: None,
            access: Default::default(),
        });
    });
    assert!(shows(
        &app,
        "Are you sure you want to delete Talk? This cannot be undone."
    ));
    assert!(shows(&app, "Delete category") && !shows(&app, "CATEGORY NAME"));
    // Enter deletes it, as the button does.
    press(&mut app, key::Named::Enter);
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert!(dialog.saving || dialog.error.is_some(), "{dialog:?}");
}

/// The kinds a server may make, each with what it's for, and a private
/// channel's second step: its roles to tick, Skip while none is, and Back.
#[test]
fn a_private_channels_dialog_goes_on_to_who_sees_it() {
    use backcord_core::application::{AccessInput, Action};
    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |server, _| {
        server.community = true;
    });
    choose(&mut app, SERVER, true, "Create channel");
    for words in ["Forum", "Announcement", "Stage"] {
        assert!(shows(&app, words), "{words}");
    }
    press(&mut app, key::Named::Escape);

    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |server, _| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 1,
                                            "permissions": "0"}),
        );
    });
    choose(&mut app, SERVER, true, "Create channel");
    assert!(shows(&app, "Create a space for organized discussions"));
    assert!(!shows(&app, "Announcement") && !shows(&app, "Next"));
    interact(&mut app, |ui| {
        ui.click(Id::new("channel-name")).expect("the name's field");
        ui.typewrite("staff");
        ui.click("Forum").expect("Forum");
        ui.click("Private Channel").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert!(dialog.access.picking && !dialog.saving, "{dialog:?}");
    assert_eq!(dialog.kind, ChannelKind::Forum);
    assert!(shows(&app, "Add members or roles") && shows(&app, "Skip"));
    // Enter in the search doesn't make it.
    press(&mut app, key::Named::Enter);
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert!(!dialog.saving && dialog.error.is_none(), "{dialog:?}");
    interact(&mut app, |ui| {
        ui.click("Mods").expect("the role");
    });
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert_eq!(dialog.access.roles, ["20"]);
    assert!(!shows(&app, "Skip") && shows(&app, "Create channel"));
    app.client
        .dispatch(Action::ChannelAccess(AccessInput::Back));
    let _ = app.sync();
    assert!(shows(&app, "CHANNEL TYPE") && shows(&app, "staff"));
}

#[test]
fn leaving_a_server_asks_first_in_red() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    choose(&mut app, SERVER, false, "Leave server");
    for words in [
        "Leave 'Test'",
        "Are you sure you want to leave Test? You won't be able to rejoin this server unless you are re-invited.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Leave without notifying other members"));
    interact(&mut app, |ui| {
        ui.click("Leave server").expect("Leave server");
    });
    let leave = app.client.state().leave.clone().expect("open");
    assert!(leave.leaving || leave.error.is_some(), "{leave:?}");
    let _ = app.update(Message::ServerDialog(
        crate::server_dialogs::Event::CloseLeave,
    ));
    assert!(app.client.state().leave.is_none());
    assert!(!shows(&app, "Leave 'Test'"));
}

#[test]
fn leaving_a_group_dm_asks_first_and_offers_to_tell_no_one() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client.apply(Event::Discord(Arc::new(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: vec![Arc::new(Conversation {
            id: "31".into(),
            name: "Hikers".into(),
            group: true,
            people: 3,
            ..Default::default()
        })],
        ..Default::default()
    })));
    let _ = app.sync();
    choose(&mut app, "discord:@me:31", false, "Leave group");
    for words in [
        "Leave 'Hikers'",
        "Are you sure you want to leave Hikers? You won't be able to rejoin this group unless you are re-invited.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Leave without notifying other members")
            .expect("the tick");
    });
    assert!(app.client.state().leave.as_ref().expect("open").silent);
    press(&mut app, key::Named::Enter);
    let leave = app.client.state().leave.clone().expect("open");
    assert!(
        leave.silent && (leave.leaving || leave.error.is_some()),
        "{leave:?}"
    );
}

#[test]
fn join_a_server_shows_the_invites_server_and_a_link_opens_it() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    // A clicked invite link opens the dialog rather than the browser.
    let _ = crate::links::follow_link(&mut app, "https://discord.gg/abc", Point::new(400.0, 300.0));
    let join = app.client.state().join.clone().expect("open");
    assert!(join.from_link && join.resolving);
    assert_eq!(join.code.as_deref(), Some("abc"));
    assert!(shows(&app, "You've been invited to join a server"));
    assert!(shows(&app, "Looking up the invite..."));
    assert!(!shows(&app, "INVITE LINK"), "no field for a clicked link");
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().join.is_none());

    // The rail's button opens Create Your Server, whose Join a Server
    // opens it with the field, which takes the keys.
    let _ = app.update(Message::Rail(crate::rail::Event::Join));
    assert!(shows(&app, "Create Your Server"));
    interact(&mut app, |ui| {
        ui.click("Join a Server").expect("Join a Server");
    });
    assert!(app.client.state().new_server.is_none());
    assert!(shows(&app, "Join a Server") && shows(&app, "Find Invite"));
    interact(&mut app, |ui| {
        ui.click(Id::new("join-invite")).expect("the field");
        ui.typewrite("abc");
    });
    change(&mut app, |state| {
        state.join = Some(JoinDialog {
            code: Some("abc".into()),
            preview: Some(InvitePreview {
                code: "abc".into(),
                server: "discord:20".into(),
                name: "Builders".into(),
                icon: None,
                room: "discord:20:21".into(),
                channel: "general".into(),
                channel_type: 0,
                voice: false,
                members: Some(42),
                online: Some(7),
                expires: None,
                inviter: None,
                description: Some("We build things.".into()),
                background: None,
                verified: true,
            }),
            ..Default::default()
        });
    });
    for words in [
        "Join a Server",
        "Builders",
        "7 online, 42 members",
        "We build things.",
        "Join Server",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Join Server").expect("Join Server");
    });
    let join = app.client.state().join.clone().expect("open");
    assert!(join.joining || join.error.is_some(), "{join:?}");
}

#[test]
fn browse_channels_opens_from_a_community_servers_list_and_searches() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.community = true;
        server.text_channels[0].topic = Some("Say **hi**".into());
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Browse channels").expect("Browse channels");
    });
    assert!(app.client.state().browse.is_some());
    assert!(shows(&app, "Browse Channels"));
    // The topic as plain text, every channel's box ticked with none followed.
    assert!(shows(&app, "Say hi"));
    assert!(shows(&app, "Lounge"));
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new(crate::browse_channels::FILTER))
            .expect("the search");
        ui.typewrite("lou");
    });
    assert_eq!(app.sidebar.browse_filter, "lou");
    assert!(!shows(&app, "Say hi"));
    assert!(shows(&app, "Join"));
}

#[test]
fn a_categorys_plus_makes_a_channel_in_it() {
    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |_, _| {});
    let category = "discord:10:4";
    assert!(app.client.app.may_create_channel(category));
    let _ = app.update(Message::Side(crate::sidebar::Event::CreateIn(
        category.into(),
    )));
    let dialog = app.client.state().channel_dialog.clone().expect("open");
    assert_eq!(dialog.kind, ChannelKind::Text);
    assert!(shows(&app, "In Talk"));
}

/// As Discord's chat button does, a voice channel's chat opens beside its
/// call, which narrows by its width and stays, and closes again.
#[test]
fn a_voice_channels_chat_opens_beside_its_call_from_its_row() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let lounge = "discord:10:14";
    let _ = app.update(Message::Side(crate::sidebar::Event::OpenChat(
        lounge.into(),
    )));
    let state = app.client.state();
    assert_eq!(state.selected.as_deref(), Some(lounge));
    assert!(state.voice_chat, "its chat");
    assert_eq!(app.header.voice_chat, Some(true));
    assert!(crate::call::stage::voice_chat_shown(&app));
    assert!(shows(&app, "Join voice"), "beside the call");
    let width = crate::call::stage::voice_chat_width(&app);
    let narrow = crate::call::stage::stage_size(&app).width;
    assert_eq!(
        crate::conversation::chat_left(&app),
        app.window.width - width,
        "its messages at the right"
    );
    let _ = app.update(Message::Side(crate::sidebar::Event::VoiceChat(false)));
    assert!(!app.client.state().voice_chat);
    assert_eq!(app.header.voice_chat, Some(false));
    assert!(shows(&app, "Join voice"), "the call alone");
    assert_eq!(crate::call::stage::stage_size(&app).width, narrow + width);
}

/// A message in a voice channel's chat opens its menu where it was right
/// clicked, over the chat at the window's right, as in a text channel.
#[test]
fn a_right_click_in_a_voice_channels_chat_opens_the_messages_menu_there() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = app.update(Message::Side(crate::sidebar::Event::OpenChat(
        "discord:10:14".into(),
    )));
    change(&mut app, |state| {
        state.messages = Arc::new(
            (0..5)
                .map(|index| {
                    Arc::new(backcord_core::chat::ChatMessage {
                        id: format!("long-{index}"),
                        item: format!("long-{index}"),
                        body: format!("Message number {index}"),
                        sender: "someone".into(),
                        author: "Someone".into(),
                        timestamp: 1_700_000_000 + index * 600,
                        ..Default::default()
                    })
                })
                .collect(),
        );
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let body = ui.find("Message number 3").expect("the message");
    let pointed = body.visible_bounds().expect("in view").center();
    super::right_click(&mut ui, "Message number 3");
    let sent: Vec<Message> = ui.into_messages().collect();
    for message in sent {
        let _ = app.update(message);
    }
    let menu = app.win.menu.as_ref().expect("a menu");
    assert_eq!(menu.item.as_deref(), Some("long-3"));
    assert!(
        (menu.at.x - pointed.x).abs() < 1.0 && (menu.at.y - pointed.y).abs() < 1.0,
        "at the pointer {pointed:?}, not {:?}",
        menu.at
    );
}

#[test]
fn channels_and_roles_leads_to_browse_channels_with_onboarding() {
    use backcord_core::application::{Action, MembershipDialog, MembershipStep, Navigation};
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.community = true;
        server.onboarding = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    assert!(shows(&app, "Channels & Roles"));
    assert!(!shows(&app, "Browse channels"), "not a row of its own");
    app.client.app.state.membership = Some(MembershipDialog {
        server: SERVER.into(),
        name: "Test".into(),
        asked: true,
        form: false,
        loading: false,
        gate: Some(Default::default()),
        step: MembershipStep::Nothing,
        answers: vec![],
        chosen: vec![],
        email_verified: true,
        sending: false,
        error: None,
    });
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Browse channels").expect("the dialog's button");
    });
    assert!(app.client.state().membership.is_none());
    assert!(app.client.state().browse.is_some());
}

#[test]
fn browse_channels_join_joins_a_voice_channels_call() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, _folder) = discord_server(permission::CONNECT, |server, _| {
        server.community = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::BrowseChannels);
    let _ = app.sync();
    assert!(app.client.state().browse.is_some());
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Join").expect("the Lounge's Join");
    });
    let joins = app.client.sent.iter().any(|command| {
        matches!(
            command,
            backcord_core::chat::Command::Voice(backcord_core::voice::Command::Join(room))
                if room == "discord:10:14"
        )
    });
    assert!(joins, "the Lounge's call joined");
}

#[test]
fn the_rails_plus_makes_a_server_of_ones_own_or_from_a_template() {
    use backcord_core::chat::{DiscordCommand, NewServerCommand, TemplatePreview};
    use backcord_core::{application::NewServerStep, chat::Command};
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = app.update(Message::Rail(crate::rail::Event::Join));
    for words in [
        "Create Your Server",
        "Create My Own",
        "START FROM A TEMPLATE",
        "Friends & Family",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Create My Own").expect("Create My Own");
    });
    assert!(shows(&app, "Tell Us More About Your Server"));
    interact(&mut app, |ui| {
        ui.click("For me and my friends").expect("for friends");
    });
    assert!(shows(&app, "Customize Your Server") && shows(&app, "SERVER NAME"));
    // Its icon can be taken off again.
    assert!(shows(&app, "No icon") && !shows(&app, "Remove"));
    app.client
        .dispatch(backcord_core::application::Action::NewServer(
            backcord_core::application::NewServerAction::Icon(Some("/none/cat.png".into())),
        ));
    let _ = app.sync();
    assert!(shows(&app, "cat.png"));
    interact(&mut app, |ui| {
        ui.click("Remove").expect("Remove");
    });
    assert!(shows(&app, "No icon"));
    interact(&mut app, |ui| {
        ui.click(Id::new("new-server-name")).expect("the name");
        ui.typewrite("Our place");
    });
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Create").expect("Create");
    });
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::NewServer(NewServerCommand::Create { name, template: None, .. }))
            if name.ends_with("Our place")
    )), "the server to make");

    // A template's link previews it first.
    press(&mut app, key::Named::Escape);
    let _ = crate::links::follow_link(
        &mut app,
        "https://discord.new/hgM48av5Q69A",
        Point::new(400.0, 300.0),
    );
    assert!(app.client.state().new_server.is_some());
    change(&mut app, |state| {
        let dialog = state.new_server.as_mut().unwrap();
        dialog.looking_up = None;
        dialog.step = NewServerStep::Template;
        dialog.template = Some(TemplatePreview {
            code: "hgM48av5Q69A".into(),
            name: "Friends & Family".into(),
            description: Some("Hang out".into()),
            usage_count: 12,
            channels: vec![
                (4, "Text Channels".into()),
                (0, "general".into()),
                (2, "Lounge".into()),
            ],
            roles: vec![],
        });
    });
    for words in [
        "Friends & Family",
        "Used 12 times",
        "# general",
        "Use This Template",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

#[test]
fn an_announcement_channel_offers_follow_where_one_cant_write_and_publish_asks_first() {
    use crate::server_dialogs::Event as Dialog;
    use backcord_core::{
        application::{Action, FollowAction, PublishAction, PublishDialog},
        backcord_discord::ready::{Overwrite, permission},
        chat::{Command, DiscordCommand},
    };
    let general = "discord:10:11";
    let (mut app, _folder) =
        super::server::discord_server(permission::MANAGE_WEBHOOKS, |server, marks| {
            let channel = &mut server.text_channels[0];
            channel.announcement = true;
            channel.overwrites = std::sync::Arc::new(vec![Overwrite {
                id: "10".into(),
                member: false,
                allow: 0,
                deny: permission::SEND_MESSAGES,
            }]);
            // As the service marks a channel this account can only read.
            marks.channel_mut(server, "11").expect("#general").access =
                backcord_core::backcord_discord::ready::Access::Locked;
        });
    app.client.dispatch(Action::Navigate(
        backcord_core::application::Navigation::Server("discord:10".into()),
    ));
    app.client.dispatch(Action::SelectRoom(general.into()));
    let _ = app.sync();
    let room = app.client.state().selected_room().cloned().expect("open");
    assert_eq!(room.id, general);
    assert!(app.client.app.is_announcement(general), "announcement");
    assert!(room.read_only, "read only");
    assert!(super::shows(
        &app,
        "Follow to get this channel's updates in your own server."
    ));
    super::interact(&mut app, |ui| {
        ui.click("Follow").expect("Follow");
    });
    assert!(super::shows(
        &app,
        "Add this channel's updates to your server!"
    ));
    assert!(super::shows(&app, "SEND TO"));
    let _ = app.update(Message::ServerDialog(Dialog::Follow(FollowAction::Server(
        "discord:10".into(),
    ))));
    let _ = app.update(Message::ServerDialog(Dialog::Follow(
        FollowAction::Channel(general.into()),
    )));
    assert!(super::shows(&app, "#general"));
    app.client.sent.clear();
    let _ = app.update(Message::ServerDialog(Dialog::Follow(FollowAction::Confirm)));
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::FollowAnnouncements { into, .. }) if into == general
    )));
    let _ = app.update(Message::ServerDialog(Dialog::Follow(FollowAction::Close)));

    // Publish's question.
    super::change(&mut app, |state| {
        state.follow = None;
        state.publish = Some(PublishDialog {
            item: "d:500".into(),
            room: general.into(),
            sending: false,
            error: None,
        });
    });
    assert!(super::shows(
        &app,
        "This message will be sent to all servers following this channel. You can edit or delete this message later, and it will update correspondingly in each following server."
    ));
    let _ = app.update(Message::ServerDialog(Dialog::Publish(
        PublishAction::Cancel,
    )));
    assert!(app.client.state().publish.is_none());
}

#[test]
fn a_channel_that_cant_be_dragged_says_why_as_discords_client_does() {
    use backcord_core::application::{ReorderAsk, ReorderRefusal};
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    super::change(&mut app, |state| {
        state.reorder_ask = Some(ReorderAsk {
            room: "discord:10:11".into(),
            refusal: ReorderRefusal::FollowsOnly,
        });
    });
    assert!(super::shows(&app, "Trying to reorder channels?"));
    assert!(super::shows(&app, "Take Me There"));
    super::change(&mut app, |state| {
        state.reorder_ask = Some(ReorderAsk {
            room: "discord:10:11".into(),
            refusal: ReorderRefusal::Pinned,
        });
    });
    assert!(super::shows(&app, "Trying to reorder a pinned channel?"));
    super::interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(app.client.state().reorder_ask.is_none());
}

#[test]
fn viewing_a_server_as_a_role_says_so_until_back_to_roles_settings() {
    use backcord_core::application::ViewAs;
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    super::change(&mut app, |state| {
        state.view_as = Some(ViewAs {
            server: "discord:10".into(),
            roles: vec!["20".into()],
        });
    });
    assert!(super::shows(&app, "You are viewing this server as 1 role."));
    super::interact(&mut app, |ui| {
        ui.click("Back to Roles Settings")
            .expect("the bar's button");
    });
    assert!(app.client.state().view_as.is_none());
    assert!(!super::shows(
        &app,
        "You are viewing this server as 1 role."
    ));
}

/// Clean Up Inactive Group DMs, from the DM list's heading: the quiet
/// groups, Select All, and leaving them all silently, which the notice
/// counts.
#[test]
fn inactive_groups_are_cleaned_up_from_the_dm_list() {
    let (mut app, _folder) = super::preview();
    let _ = app.update(Message::ServerDialog(
        crate::server_dialogs::Event::CleanUp(backcord_core::application::CleanUpInput::Open),
    ));
    assert!(shows(&app, "Clean Up Inactive Group DMs"));
    assert!(shows(&app, "Old raid team"));
    assert!(shows(&app, "Summer trip"));
    assert!(shows(&app, "Leave Group DMs Silently"), "none ticked yet");
    interact(&mut app, |ui| {
        ui.click("Select All").expect("Select All");
    });
    assert!(shows(&app, "Unselect All"));
    interact(&mut app, |ui| {
        ui.click("Leave 2 Group DMs Silently").expect("the button");
    });
    assert!(app.client.state().clean_up.is_none());
    assert!(shows(&app, "Left 2 Group DMs"));
}

/// The voice channel this account is in, where it may set the status,
/// offers "Set a channel status" under its name, whose click opens the
/// status dialog, where Escape cancels; without the permission the line
/// isn't there, and a status set shows as text that opens nothing.
#[test]
fn the_voice_channel_this_account_is_in_offers_its_status_where_it_may_set_it() {
    const LOUNGE: &str = "discord:10:14";
    let in_lounge = |extra: u64, status: Option<&str>| {
        use backcord_core::application::{Action, Navigation};
        let (mut app, folder) = discord_server(extra, |_, _| {});
        app.client
            .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
        let status = status.map(Arc::from);
        change(&mut app, move |state| {
            state.voice.room = Some(LOUNGE.into());
            state.voice.phase = backcord_core::voice::Phase::Connected;
            let lounge = state.rooms.iter_mut().find(|room| room.id == LOUNGE);
            Arc::make_mut(lounge.expect("the Lounge")).voice_status = status;
        });
        (app, folder)
    };
    let (mut app, _folder) = in_lounge(permission::SET_VOICE_CHANNEL_STATUS, None);
    assert!(shows(&app, "Set a channel status"));
    interact(&mut app, |ui| {
        ui.click("Set a channel status").expect("the line");
    });
    let dialog = app
        .client
        .state()
        .channel_dialog
        .clone()
        .expect("the dialog");
    assert_eq!(dialog.ask, ChannelAsk::Status(LOUNGE.into()));
    assert!(shows(&app, "What are we chatting about?"));
    assert!(shows(&app, "Set Status"));
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().channel_dialog.is_none());

    // A status set shows instead, and sets it too.
    let (mut app, _folder) = in_lounge(permission::SET_VOICE_CHANNEL_STATUS, Some("Chilling"));
    assert!(shows(&app, "Chilling") && !shows(&app, "Set a channel status"));
    interact(&mut app, |ui| {
        ui.click("Chilling").expect("the status");
    });
    assert!(app.client.state().channel_dialog.is_some());

    // Without the permission, no line, and the status opens nothing.
    let (app, _folder) = in_lounge(0, None);
    assert!(!shows(&app, "Set a channel status"));
    let (mut app, _folder) = in_lounge(0, Some("Chilling"));
    assert!(shows(&app, "Chilling"));
    interact(&mut app, |ui| {
        ui.click("Chilling").expect("the status");
    });
    assert!(app.client.state().channel_dialog.is_none());
}

/// The rail's Quests, right under Add a server, opens the Quests page:
/// each quest's card says what to do and how far it got, Accept Quest asks
/// Discord, and a game BACKCORD can't play for says to do it in Discord.
#[test]
fn the_quests_page_lists_quests_and_accepts_one() {
    use backcord_core::{
        application::QuestInput,
        quests::{QuestAnswer, QuestList},
    };
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = app.update(Message::Rail(crate::rail::Event::Quests));
    assert!(app.client.state().quests.open);
    assert!(shows(&app, "Loading the Quests..."));
    let quest = |id: &str, name: &str, kind: &str, enrolled: bool| {
        serde_json::json!({
            "id": id,
            "config": {
                "starts_at": "2026-01-01T00:00:00+00:00",
                "expires_at": "2999-01-01T00:00:00+00:00",
                "application": {"id": "77", "name": "Game"},
                "messages": {"quest_name": name, "game_title": "Space Game", "game_publisher": "Studio"},
                "task_config_v2": {"join_operator": "or", "tasks": {
                    kind: {"type": kind, "target": 900, "applications": [{"id": "77"}]}
                }},
                "rewards_config": {"rewards": [{"type": 4, "orb_quantity": 700,
                    "messages": {"name": "700 Orbs", "name_with_article": "700 Orbs"}}], "platforms": [0]}
            },
            "user_status": if enrolled {
                serde_json::json!({"quest_id": id, "enrolled_at": "2026-01-02T00:00:00+00:00",
                    "progress": {kind: {"value": 450}}})
            } else {
                serde_json::Value::Null
            }
        })
    };
    let list = QuestList::parse(&serde_json::json!({"quests": [
        quest("1", "Play Space Game", "PLAY_ON_DESKTOP", true),
        quest("2", "Space on Xbox", "PLAY_ON_XBOX", false),
    ]}));
    app.client.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    let _ = app.sync();
    for words in [
        "Play Space Game",
        "Play Space Game for 15 minutes with your Discord client open and win 700 Orbs.",
        "Quest progress: 50%",
        "Space on Xbox",
        "Accept Quest",
        "Reward: 700 Orbs",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Accept Quest").expect("Accept Quest");
    });
    assert!(shows(&app, "Accepting..."));
    let _ = app.update(Message::ServerDialog(crate::server_dialogs::Event::Quest(
        QuestInput::Details(Some("2".into())),
    )));
    assert!(shows(
        &app,
        "BACKCORD can't make progress on this one: do it in Discord."
    ));
    assert!(shows(&app, "Why am I seeing this Quest?"));
    press(&mut app, key::Named::Escape);
    assert!(!app.client.state().quests.open);
}

/// The Quests page's header shows this account's Orbs; a completed quest
/// past the time to claim it shows no Claim Reward but "Quest expired",
/// and Discord's "already claimed" (260010) takes Claim Reward away with
/// no error.
#[test]
fn the_quests_page_shows_the_orbs_and_no_claim_for_a_claimed_or_expired_reward() {
    use backcord_core::quests::{QuestAnswer, QuestList};
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = app.update(Message::Rail(crate::rail::Event::Quests));
    let quest = |id: &str, name: &str, claim_by: &str| {
        serde_json::json!({
            "id": id,
            "config": {
                "starts_at": "2026-01-01T00:00:00+00:00",
                "expires_at": "2999-01-01T00:00:00+00:00",
                "messages": {"quest_name": name, "game_title": "Space Game"},
                "task_config_v2": {"join_operator": "or", "tasks": {
                    "WATCH_VIDEO": {"type": "WATCH_VIDEO", "target": 30}
                }},
                "rewards_config": {"rewards": [{"type": 3,
                    "messages": {"name": "Space Helmet", "name_with_article": "a Space Helmet"}}],
                    "rewards_expire_at": claim_by, "platforms": [0]}
            },
            "user_status": {"quest_id": id, "enrolled_at": "2026-01-02T00:00:00+00:00",
                "completed_at": "2026-01-03T00:00:00+00:00", "claimed_at": null,
                "progress": {"WATCH_VIDEO": {"value": 30}}}
        })
    };
    let list = QuestList::parse(&serde_json::json!({"quests": [
        quest("1", "Too late", "2026-01-10T00:00:00+00:00"),
    ]}));
    app.client.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    app.client.apply(Event::Quests(QuestAnswer::Orbs(Ok(1500))));
    let _ = app.sync();
    assert!(shows(&app, "1500 Orbs"));
    assert!(shows(&app, "Too late"));
    assert!(shows(&app, "Quest expired"));
    assert!(!shows(&app, "Claim Reward"));

    let list = QuestList::parse(&serde_json::json!({"quests": [
        quest("2", "Claimed elsewhere", "2999-01-01T00:00:00+00:00"),
    ]}));
    app.client.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Claim Reward").expect("Claim Reward");
    });
    app.client.apply(Event::Quests(QuestAnswer::AlreadyClaimed {
        quest: "2".into(),
    }));
    let _ = app.sync();
    assert!(!shows(&app, "Claim Reward"));
    assert!(!shows(&app, "Claimed elsewhere"), "off to Claimed Quests");
    assert!(app.client.state().quests.errors.is_empty());
}

/// Questify, off unless turned on: the rail's Quests button counts the
/// unclaimed quests, a card's menu ignores one (kept on this device, and no
/// longer counted), the Questify sort groups the quests, and its Display
/// hides the button.
#[test]
fn questify_counts_unclaimed_quests_and_ignores_one() {
    use crate::settings::{Event as Settings, Pref, QuestifyChange};
    use backcord_core::{
        application::QuestSort,
        quests::{QuestAnswer, QuestList},
    };
    let (mut app, _folder) = discord_server(0, |_, _| {});
    assert!(
        app.client.state().quests.questify.is_none(),
        "off by default"
    );
    app.layout.prefs.questify = Some(true);
    crate::questify::apply(&mut app.client, &app.layout.prefs);
    assert!(app.client.state().quests.questify.is_some());
    let quest = |id: &str| {
        serde_json::json!({
            "id": id,
            "config": {
                "starts_at": "2026-01-01T00:00:00+00:00",
                "expires_at": "2999-01-01T00:00:00+00:00",
                "messages": {"quest_name": format!("Quest {id}"), "game_title": "Space Game"},
                "task_config_v2": {"join_operator": "or", "tasks": {
                    "WATCH_VIDEO": {"type": "WATCH_VIDEO", "target": 30}
                }},
                "rewards_config": {"rewards": [{"type": 4, "orb_quantity": 700,
                    "messages": {"name": "700 Orbs"}}], "platforms": [0]}
            },
            "user_status": null
        })
    };
    let list = QuestList::parse(&serde_json::json!({"quests": [quest("1"), quest("2")]}));
    app.client.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    let _ = app.sync();
    let button = |app: &App| {
        app.rail
            .items
            .iter()
            .find(|item| item.kind == crate::rail::Kind::Quests)
            .map(|item| (item.badge.clone(), item.unread))
    };
    assert_eq!(button(&app), Some(("2".to_owned(), true)));

    // The page opens in Questify's order, with no sorts or filters to pick.
    let _ = app.update(Message::Questify(crate::questify::Event::Click(0)));
    assert!(app.client.state().quests.open);
    assert_eq!(app.client.state().quests.sort, QuestSort::Questify);
    assert!(!shows(&app, "Most Recent"));
    assert!(!shows(&app, "Avatar Decoration"));

    // A card's menu: Mark as Ignored.
    let _ = app.update(Message::Questify(crate::questify::Event::CardMenu(
        "1".into(),
    )));
    let rows: Vec<String> = app
        .win
        .menu
        .as_ref()
        .map(|menu| menu.rows.iter().map(|row| row.label.to_string()).collect())
        .unwrap_or_default();
    assert_eq!(rows, ["Enroll in Quest", "Mark as Ignored"]);
    let _ = crate::questify::menu_act(&mut app, "ignore:1");
    assert_eq!(app.layout.prefs.questify_settings.ignored, ["1"]);
    assert_eq!(button(&app), Some(("1".to_owned(), true)));
    let shown: Vec<String> = app
        .client
        .state()
        .quests
        .shown(backcord_core::clock::now_ms())
        .iter()
        .map(|quest| quest.id.clone())
        .collect();
    assert_eq!(shown, ["2", "1"], "the ignored after the unclaimed");

    // Display: Never, in Extra Features' Questify.
    let _ = app.update(Message::ServerDialog(crate::server_dialogs::Event::Quest(
        backcord_core::application::QuestInput::Close,
    )));
    let _ = app.update(Message::Settings(Settings::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(Settings::Extra(Some(
        crate::settings::Extra::Questify,
    ))));
    assert!(shows(
        &app,
        "Prevent Video Quests from pausing when losing focus"
    ));
    let _ = app.update(Message::Settings(Settings::Pref(Pref::QuestifySet(
        QuestifyChange::Display(2),
    ))));
    let _ = app.sync();
    assert_eq!(button(&app), None);
    // Questify off: BACKCORD's own button, without a count.
    let _ = app.update(Message::Settings(Settings::Pref(Pref::Questify(false))));
    let _ = app.sync();
    assert_eq!(button(&app), Some((String::new(), false)));
    assert!(app.client.state().quests.questify.is_none());
}

/// The Quest bar over the account's card opens the Quests page on its quest,
/// and closed it stays closed for that quest, kept on this device.
#[test]
fn the_quest_bar_opens_its_quest_and_stays_closed() {
    use backcord_core::quests::{QuestAnswer, QuestList};
    let (mut app, folder) = discord_server(0, |_, _| {});
    let list = QuestList::parse(&serde_json::json!({"quests": [{
        "id": "1",
        "config": {
            "starts_at": "2026-01-01T00:00:00+00:00",
            "expires_at": "2999-01-01T00:00:00+00:00",
            "messages": {"quest_name": "Fly to the Moon", "game_title": "Space Game"},
            "task_config_v2": {"join_operator": "or", "tasks": {
                "WATCH_VIDEO": {"type": "WATCH_VIDEO", "target": 30}
            }},
            "rewards_config": {"rewards": [{"type": 4, "orb_quantity": 700,
                "messages": {"name": "700 Orbs"}}], "platforms": [0]}
        },
        "user_status": null
    }]}));
    app.client.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    let _ = app.sync();
    assert!(shows(&app, "Reward: 700 Orbs"));
    interact(&mut app, |ui| {
        ui.click("Fly to the Moon").expect("the bar");
    });
    let page = &app.client.state().quests;
    assert!(page.open);
    assert_eq!(page.details.as_deref(), Some("1"));
    press(&mut app, key::Named::Escape);
    assert!(shows(&app, "Fly to the Moon"));
    let _ = app.update(Message::Questify(crate::questify::Event::CloseBar(
        "1".into(),
    )));
    assert!(!shows(&app, "Fly to the Moon"));
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.prefs.quest_bar_closed, ["1"]);
}

/// A picture chosen for a group's icon or an event's cover goes to the
/// dialog its file dialog was opened from, not to another opened since.
#[test]
fn a_picture_chosen_goes_only_to_the_dialog_that_asked() {
    use crate::server_dialogs::Event as Dialog;
    use backcord_core::application::{Action, EventsAction, EventsPage};
    let (mut app, _folder) = discord_server(permission::CREATE_EVENTS, |_, _| {});
    let group = |id: &str| ChannelAsk::Group(format!("discord:@me:{id}"));
    change(&mut app, |state| {
        state.channel_dialog = Some(ChannelDialog {
            ask: group("21"),
            server: String::new(),
            server_name: String::new(),
            name: "Hikers".into(),
            kind: ChannelKind::Text,
            settings: Some(ChannelSettings::default()),
            saving: false,
            error: None,
            icon: None,
            access: Default::default(),
        });
    });
    let icon = |app: &App| {
        let dialog = app.client.state().channel_dialog.as_ref();
        dialog.expect("the group's dialog").icon.clone()
    };
    let chosen =
        |id: &str| Message::ServerDialog(Dialog::GroupIconPicked(group(id), Some("/a.png".into())));
    let _ = app.update(chosen("20"));
    assert_eq!(icon(&app), None, "chosen for another group");
    let _ = app.update(chosen("21"));
    assert_eq!(icon(&app).as_deref(), Some("/a.png"));
    // Its picture shows once it's read, and only while it's the one chosen:
    // the view reads no file.
    let square = || iced::advanced::image::Handle::from_rgba(1, 1, vec![255; 4]);
    let read = |path: &str| Message::ServerDialog(Dialog::IconRead(path.into(), Some(square())));
    let shown = |app: &App| app.server_dialogs.icon_of("/a.png").is_some();
    let _ = app.update(read("/before.png"));
    assert!(!shown(&app) && app.server_dialogs.icon_of("/before.png").is_none());
    let _ = app.update(read("/a.png"));
    assert!(shown(&app));
    // The same file chosen again may have changed: it's read again.
    let _ = app.update(chosen("21"));
    assert!(!shown(&app));

    change(&mut app, |state| state.channel_dialog = None);
    for action in [EventsAction::Open(SERVER.into()), EventsAction::New] {
        app.client.dispatch(Action::Events(action));
    }
    let _ = app.sync();
    let cover = |app: &App| {
        let dialog = app.client.state().events_dialog.as_ref();
        match &dialog.expect("the Events dialog").page {
            EventsPage::Form(form) => form.cover.clone(),
            _ => panic!("not the form"),
        }
    };
    let chosen = |event: Option<&str>| {
        let form = (SERVER.to_owned(), event.map(str::to_owned));
        Message::ServerDialog(Dialog::CoverPicked(form, Some("/b.png".into())))
    };
    let _ = app.update(chosen(Some("1")));
    assert_eq!(cover(&app), None, "chosen for another event");
    let _ = app.update(chosen(None));
    assert_eq!(cover(&app).as_deref(), Some("/b.png"));
}
