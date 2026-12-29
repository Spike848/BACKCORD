//! Manage Members' From a List, the lists of powerful and unused roles, and
//! Channel Templates, as the window shows them.

use std::sync::Arc;

use backcord_core::{
    application::{Action, ManyInput, RoleInput, RoleTab},
    chat::{
        Event as CoreEvent, JoinMethod, ListedMember, MemberChange, MemberLookup, PacedKind,
        PacedStep, RoleDetail, RoleMember, RoomNotMade, ServerRoles, ServerSettingsPage,
        SettingsSection,
    },
};
use iced::{
    Task,
    keyboard::{self, key},
    widget::text_editor,
};

use super::{interact, server::discord_server, shows};
use crate::{
    app::{App, Message},
    channel_extras,
    channel_templates::Event,
    settings::{
        Event as SettingsEvent, Pref,
        channel_extras_page::{ChannelExtras, Setting, TEMPLATES, text_of},
    },
};

const SERVER: &str = "discord:10";

/// Roles open, where she holds Staff, over Crew.
fn roles() -> (App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::permission;

    crate::tests::install_fonts();
    let extra = permission::MANAGE_ROLES;
    let (mut app, folder) = discord_server(extra, |server, marks| {
        marks.roles = vec!["20".into()];
        Arc::make_mut(&mut server.role_positions).insert("20".into(), 2);
        Arc::make_mut(&mut server.roles).insert("20".into(), 0);
    });
    super::server::open_settings(&mut app);
    app.client
        .dispatch(Action::ServerSettingsSection(SettingsSection::Roles));
    let role = |id: &str, name: &str, position: i64, permissions: u64, members| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        permissions,
        members,
        ..Default::default()
    };
    super::server::load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Staff", 2, permission::BAN_MEMBERS, 1),
                role("30", "Crew", 1, 0, 0),
                role("10", "@everyone", 0, permission::VIEW_CHANNEL, 0),
            ],
            ..Default::default()
        }),
    );
    let _ = app.sync();
    (app, folder)
}

fn many(app: &mut App, input: ManyInput) {
    app.client.dispatch(Action::Roles(RoleInput::Many(input)));
    let _ = app.sync();
}

fn apply(app: &mut App, event: CoreEvent) {
    app.client.apply(event);
    let _ = app.sync();
}

fn escape(app: &mut App) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        Default::default(),
    ));
}

fn member(id: &str, name: &str, held: &[&str]) -> ListedMember {
    ListedMember {
        person: RoleMember {
            id: id.into(),
            name: name.into(),
            username: None,
            avatar: String::new(),
        },
        roles: held.iter().map(|&role| role.to_owned()).collect(),
        joined: 0,
        timed_out_until: 0,
        unusual_dms: false,
        spammer: false,
        quarantined: false,
        pending: false,
        bypassed: false,
        joined_by: JoinMethod::default(),
        bot: false,
    }
}

#[test]
fn a_role_goes_to_a_list_of_people_after_it_shows_who() {
    let (mut app, _folder) = roles();
    for input in [
        RoleInput::Open(Some("30".into())),
        RoleInput::Tab(RoleTab::Members),
    ] {
        app.client.dispatch(Action::Roles(input));
    }
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Give or take it from a list of people")
            .expect("the link");
    });
    assert!(shows(&app, "Members from a List"));
    many(&mut app, ManyInput::Text("5 6 7".into()));
    interact(&mut app, |ui| {
        ui.click("Find Members").expect("the button");
    });
    apply(
        &mut app,
        CoreEvent::MembersListed {
            server: SERVER.into(),
            entries: vec!["5".into(), "6".into(), "7".into()],
            result: Ok(MemberLookup {
                found: vec![member("5", "Ann", &[]), member("6", "Bob", &["30"])],
                unmatched: vec!["7 (no member found)".into()],
            }),
        },
    );
    for words in ["Ann", "They have it already", "Bob", "Not matched"] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Give it to 1 member").expect("the button");
    });
    assert!(shows(&app, "Changing members: 0 of 1…"));
    let step = PacedStep::Member {
        server: SERVER.into(),
        user: "5".into(),
        change: MemberChange::Role {
            role: "30".into(),
            add: true,
        },
    };
    apply(
        &mut app,
        CoreEvent::ChangesMade {
            went: vec![],
            failed: vec![step],
        },
    );
    apply(
        &mut app,
        CoreEvent::PacedDone {
            kind: PacedKind::Members,
            done: 0,
            total: 1,
            failures: vec!["Missing Permissions".into()],
            stopped: false,
            jobs: 0,
        },
    );
    assert!(shows(&app, "Discord refused these"));
    assert!(shows(&app, "Try Again"));
    escape(&mut app);
    assert!(!shows(&app, "Members from a List"));
    assert!(app.client.state().server_settings.is_some());
}

#[test]
fn powerful_and_unused_roles_are_listed_with_why() {
    let (mut app, _folder) = roles();
    interact(&mut app, |ui| {
        ui.click("Roles with a lot of power").expect("the link");
    });
    assert!(shows(&app, "CAN ACT ON OTHER PEOPLE"));
    assert!(shows(&app, "Can ban people and delete what they wrote."));
    escape(&mut app);
    assert!(!shows(&app, "CAN ACT ON OTHER PEOPLE"));
    interact(&mut app, |ui| {
        ui.click("Roles nobody uses").expect("the link");
    });
    assert!(shows(&app, "NOBODY HOLDS THEM"));
    assert!(shows(
        &app,
        "Nobody holds it, and no channel's permissions name it."
    ));
    // The rooms are Channel Health's, over it; Escape closes that first.
    interact(&mut app, |ui| {
        ui.click("Channels nobody uses").expect("the button");
    });
    assert!(shows(&app, "Channel health of Test"));
    escape(&mut app);
    assert!(!shows(&app, "Channel health of Test"));
    assert!(shows(&app, "NOBODY HOLDS THEM"));
}

fn templates(app: &mut App, event: Event) {
    let _ = channel_extras::update(app, channel_extras::Event::Templates(event));
    let _ = app.sync();
}

fn written(app: &App, name: &str) -> String {
    text_of(&app.layout.prefs, &format!("{TEMPLATES}{name}")).to_owned()
}

#[test]
fn a_template_is_kept_previewed_and_made() {
    use backcord_core::backcord_discord::ready::permission;

    crate::tests::install_fonts();
    let (mut app, _folder) = discord_server(permission::MANAGE_CHANNELS, |_, _| {});
    let offered = |app: &App| {
        channel_extras::place_rows(app, SERVER, true)
            .into_iter()
            .find(|row| row.label == "Channel Templates")
    };
    assert!(offered(&app).is_none(), "off as it starts");
    let on = Setting::On(ChannelExtras::ChannelTemplates, true);
    let _ = app.settings_apply(SettingsEvent::Pref(Pref::ChannelExtras(on)));
    let row = offered(&app).expect("its row");
    let _ = channel_extras::menu_act(&mut app, &row.key, Task::none());
    assert!(shows(&app, "Channel templates for Test"));

    let paste = text_editor::Edit::Paste(Arc::new("= Games\n# Big Chat | Hello".to_owned()));
    templates(&mut app, Event::Edit(text_editor::Action::Edit(paste)));
    templates(&mut app, Event::Name("Mine".into()));
    templates(&mut app, Event::Save);
    assert_eq!(written(&app, "Mine"), "= Games\n# Big Chat | Hello");
    // The server's own take its place, and it can come back.
    templates(&mut app, Event::FromServer);
    assert!(shows(&app, "Bring Back the Text Before"));
    templates(&mut app, Event::Pick("Mine".into()));

    interact(&mut app, |ui| {
        ui.click("Preview").expect("the button");
    });
    for words in ["Games", "big-chat", "Hello"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(app.client.state().room_run.is_none(), "nothing made yet");
    interact(&mut app, |ui| {
        ui.click("Create 2 channels").expect("the button");
    });
    assert!(shows(&app, "Creating channels: 0 of 2…"));
    apply(
        &mut app,
        CoreEvent::RoomsMade {
            server: SERVER.into(),
            done: 1,
            failed: vec![RoomNotMade {
                name: "big-chat".into(),
                why: "No".into(),
            }],
            ended: true,
        },
    );
    assert!(shows(&app, "1 of 2 created."));
    assert!(shows(&app, "big-chat: No"));
    interact(&mut app, |ui| {
        ui.click("Done").expect("the button");
    });
    assert!(app.client.state().room_run.is_none());
    templates(&mut app, Event::Remove);
    assert_eq!(written(&app, "Mine"), "");
    escape(&mut app);
    assert!(!shows(&app, "Channel templates for Test"));
}
