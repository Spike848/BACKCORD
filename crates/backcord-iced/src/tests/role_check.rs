//! Who loses what: the button over a role's changed permissions opens the
//! panel, which says what the core found and closes before anything else.

use std::sync::Arc;

use backcord_core::{
    application::{Action, RoleInput, RoleTab},
    chat::{
        Event, RoleChanged, RoleCheck, RoleCheckAsk, RoleDetail, ServerRoles, ServerSettingsPage,
        SettingsSection,
    },
};
use iced::keyboard::{self, key};

use super::{interact, shows};
use crate::app::{App, Message};

const SERVER: &str = "discord:10";
const KICK: u64 = 1 << 1;

/// Roles open on Crew's Permissions, with Kick Members turned off and not
/// saved.
fn crew_without_kick() -> (App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::permission;

    crate::tests::install_fonts();
    // She holds Staff, over Crew, which may kick.
    let extra = permission::MANAGE_ROLES;
    let (mut app, folder) = super::server::discord_server(extra, |server, marks| {
        marks.roles = vec!["20".into()];
        Arc::make_mut(&mut server.role_positions).insert("20".into(), 2);
        Arc::make_mut(&mut server.roles).insert("20".into(), KICK);
    });
    super::server::open_settings(&mut app);
    app.client
        .dispatch(Action::ServerSettingsSection(SettingsSection::Roles));
    let role = |id: &str, name: &str, position: i64, permissions: u64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        permissions,
        members: 3,
        ..Default::default()
    };
    super::server::load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Staff", 2, KICK),
                role("30", "Crew", 1, KICK),
                role("10", "@everyone", 0, extra),
            ],
            ..Default::default()
        }),
    );
    for input in [
        RoleInput::Open(Some("30".into())),
        RoleInput::Tab(RoleTab::Permissions),
    ] {
        app.client.dispatch(Action::Roles(input));
    }
    let _ = app.sync();
    assert!(!shows(&app, "Who loses what"), "nothing changed yet");
    app.client
        .dispatch(Action::Roles(RoleInput::Permission(KICK)));
    let _ = app.sync();
    (app, folder)
}

fn asked(app: &App) -> Option<RoleCheckAsk> {
    let settings = app.client.state().server_settings.as_ref()?;
    settings.role_check.as_ref().map(|panel| panel.ask.clone())
}

fn answer(app: &mut App, found: RoleCheck) {
    let ask = asked(app).expect("the panel");
    app.client.apply(Event::RoleChecked {
        server: SERVER.into(),
        ask,
        result: Ok(Box::new(found)),
    });
    let _ = app.sync();
}

fn found() -> RoleCheck {
    RoleCheck {
        permissions: vec![RoleChanged {
            bit: 1,
            given: Some(false),
            lose: vec!["Ann".into(), "Bob".into()],
            gain: vec![],
            keep: vec![("Cara".into(), Some("Staff".into()))],
        }],
        hidden: vec!["mods-only".into()],
        shown: vec![],
        checked: 3,
        failed: None,
    }
}

#[test]
fn the_panel_names_who_loses_a_permission_and_escape_closes_it_first() {
    let (mut app, _folder) = crew_without_kick();
    interact(&mut app, |ui| {
        ui.click("Who loses what").expect("the button");
    });
    assert_eq!(
        asked(&app),
        Some(RoleCheckAsk::Permissions {
            role: "30".into(),
            permissions: 0
        })
    );
    answer(&mut app, found());
    for words in [
        "3 people checked",
        "Lose it: Ann, Bob",
        "Keep it through another role: Cara (Staff)",
        "mods-only",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        Default::default(),
    ));
    let settings = app.client.state().server_settings.as_ref();
    let settings = settings.expect("the settings stay");
    assert!(settings.role_check.is_none(), "the panel closed");
    assert!(settings.change().is_some(), "and the draft waits as it was");
}

#[test]
fn the_panel_speaks_italian() {
    let (mut app, _folder) = crew_without_kick();
    interact(&mut app, |ui| {
        ui.click("Who loses what").expect("the button");
    });
    let _italian = backcord_iced_kit::i18n::italian_here();
    answer(&mut app, found());
    assert!(shows(&app, "Chi perde cosa"));
    assert!(shows(&app, "Lo perdono: Ann, Bob"));
}
