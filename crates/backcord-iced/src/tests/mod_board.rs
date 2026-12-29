//! Moderator Board, Compare Roles, Server Backup and Join Rush Warning as
//! the window shows them, in English and in Italian.

use std::{collections::HashMap, path::PathBuf};

use backcord_core::{
    application::{Action, BackupInput, RoleInput, SettingsPage},
    backcord_discord::ready::permission,
    chat::{
        AuditEntry, AuditLog, AuditUser, BackupChange, BackupChanged, BackupDifference, BackupDone,
        BackupItem, BackupValue, BackupWho, BackupWork, Command, DiscordCommand, Event, RoleDetail,
        ServerRoles, ServerSettingsPage, SettingsSection,
    },
};

use super::{
    interact, preview,
    server::{discord_server, load, open_settings},
    shows,
};
use crate::{
    app::App,
    settings::{
        self, Pref,
        channel_extras_page::{self, ChannelExtras, Setting},
    },
};

const SERVER: &str = "discord:10";

fn tall(app: &mut App) {
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1400.0);
}

/// Goes to a page of the settings.
fn go(app: &mut App, page: &str) {
    interact(app, |ui| {
        ui.click(page).expect("the page in the column");
    });
}

/// Answers every page of the audit log the board asks for; a ban by carol
/// of bob is the only entry.
fn answer(app: &mut App) {
    let now = backcord_core::clock::now_ms();
    loop {
        let asked = app
            .client
            .sent
            .iter()
            .rev()
            .find_map(|command| match command {
                Command::Discord(DiscordCommand::AuditLog { query, .. }) => Some(query.clone()),
                _ => None,
            });
        let Some(query) = asked else { break };
        app.client.sent.clear();
        let entries = if query.action == Some(22) {
            vec![AuditEntry {
                id: ((now - 60_000 - 1_420_070_400_000) << 22).to_string(),
                action: 22,
                target: Some("7".into()),
                user: Some("5".into()),
                ..Default::default()
            }]
        } else {
            vec![]
        };
        let user = |name: &str| AuditUser {
            name: name.into(),
            avatar: String::new(),
        };
        app.client.apply(Event::AuditLogLoaded {
            server: SERVER.into(),
            query,
            result: Ok(AuditLog {
                entries,
                users: [("5", user("carol")), ("7", user("bob"))]
                    .into_iter()
                    .map(|(id, user)| (id.to_owned(), user))
                    .collect(),
                names: HashMap::default(),
            }),
        });
    }
    let _ = app.sync();
}

#[test]
fn the_board_lists_what_happened_and_shows_one_kind_alone() {
    let (mut app, _folder) = discord_server(permission::VIEW_AUDIT_LOG, |_, _| {});
    crate::tests::install_fonts();
    tall(&mut app);
    open_settings(&mut app);
    go(&mut app, "Moderator Board");
    answer(&mut app);
    app.client.apply(Event::MemberJoined {
        server: SERVER.into(),
        user: "8".into(),
        name: "dave".into(),
        joined: backcord_core::clock::now_ms(),
    });
    let _ = app.sync();
    assert!(shows(&app, "dave joined the server."));
    assert!(super::tabs_to(&app, "dave joined the server."));
    assert!(!shows(&app, "Nothing to show yet."));
    interact(&mut app, |ui| {
        ui.click("Kicks").expect("the choice");
    });
    assert!(!shows(&app, "dave joined the server."));
    assert!(shows(&app, "Nothing to show yet."));

    let _italian = backcord_iced_kit::i18n::italian_here();
    for words in ["Bacheca dei moderatori", "Espulsioni", "Uscite"] {
        assert!(shows(&app, words), "{words}");
    }
}

fn role(id: &str, name: &str, position: i64, permissions: u64) -> RoleDetail {
    RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        permissions,
        ..Default::default()
    }
}

#[test]
fn two_roles_open_side_by_side_from_roles() {
    let (mut app, _folder) = discord_server(permission::MANAGE_ROLES, |_, _| {});
    crate::tests::install_fonts();
    tall(&mut app);
    open_settings(&mut app);
    app.client
        .dispatch(Action::ServerSettingsSection(SettingsSection::Roles));
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Mods", 2, permission::KICK_MEMBERS),
                role("30", "Helpers", 1, 0),
                role("10", "@everyone", 0, permission::VIEW_CHANNEL),
            ],
            ..Default::default()
        }),
    );
    interact(&mut app, |ui| {
        ui.click("Compare Roles").expect("the button");
    });
    for words in [
        "PERMISSIONS THAT DIFFER",
        "Kick, Approve, and Reject Members",
        "Yes",
        "NEITHER GIVES",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    {
        let _italian = backcord_iced_kit::i18n::italian_here();
        assert!(shows(&app, "PERMESSI DIVERSI"));
    }
    interact(&mut app, |ui| {
        ui.click("Close").expect("Close");
    });
    let settings = app.client.state().server_settings.as_ref().unwrap();
    assert!(settings.role_compare.is_none());
    // The same role twice differs in nothing.
    let same = ["20".to_owned(), "20".to_owned()];
    app.client
        .dispatch(Action::Roles(RoleInput::Compare(Some(same))));
    let _ = app.sync();
    assert!(shows(&app, "Both give the same permissions."));
}

#[test]
fn a_backup_says_what_changed_and_offers_no_way_back() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    crate::tests::install_fonts();
    tall(&mut app);
    open_settings(&mut app);
    go(&mut app, "Server Backup");
    assert!(shows(&app, "Save a Backup") && shows(&app, "Compare with a Backup"));
    assert!(!shows(&app, "Restore"));
    let work = BackupWork::Compare(PathBuf::from("Test.json"));
    let run = BackupInput::Run(SERVER.into(), work.clone());
    app.client.dispatch(Action::ServerBackup(run));
    let _ = app.sync();
    assert!(shows(&app, "Comparing with the backup…"));
    let value = |key: &str, from: i64, to: i64| BackupDifference::Value {
        key: key.into(),
        from: BackupValue::Number(from),
        to: BackupValue::Number(to),
    };
    app.client.apply(Event::ServerBackupDone {
        server: SERVER.into(),
        work,
        result: Ok(BackupDone::Compared {
            taken: 1_790_000_000,
            changes: vec![
                BackupChange {
                    item: BackupItem::Server,
                    name: "Test".into(),
                    changed: BackupChanged::Changed(vec![value("verification_level", 1, 3)]),
                },
                BackupChange {
                    item: BackupItem::Channel(0),
                    name: "general".into(),
                    changed: BackupChanged::Changed(vec![
                        BackupDifference::Moved,
                        BackupDifference::Right {
                            who: BackupWho::Role("Mods".into()),
                            bit: 11,
                            from: None,
                            to: Some(false),
                        },
                    ]),
                },
                BackupChange {
                    item: BackupItem::Role,
                    name: "Old".into(),
                    changed: BackupChanged::Removed,
                },
            ],
        }),
    });
    let _ = app.sync();
    for words in [
        "Verification Level: it was Low, now High",
        "Moved",
        "Old",
        "Removed",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _italian = backcord_iced_kit::i18n::italian_here();
    assert!(shows(&app, "Livello di verifica: era Basso, ora Alto"));
}

#[test]
fn leaving_the_page_keeps_nothing_of_it() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    tall(&mut app);
    open_settings(&mut app);
    go(&mut app, "Server Backup");
    go(&mut app, "Moderator Board");
    let page = |app: &App| {
        let settings = app.client.state().server_settings.as_ref();
        settings.and_then(|settings| settings.page.clone())
    };
    assert!(matches!(page(&app), Some(SettingsPage::ModBoard(_))));
}

/// Join Rush Warning says one line, only once it's switched on, from the
/// count written.
#[test]
fn a_join_rush_is_one_line_and_only_when_asked_for() {
    let (mut app, _folder) = preview();
    crate::tests::install_fonts();
    app.client.app = backcord_core::application::member_server(&["30"]);
    app.client.app.state.preview = true;
    let mut people = 1000;
    let mut join = |app: &mut App, many: u32| {
        for _ in 0..many {
            people += 1;
            app.client.apply(Event::MemberJoined {
                server: SERVER.into(),
                user: people.to_string(),
                name: "x".into(),
                joined: backcord_core::clock::now_ms(),
            });
        }
        let _ = app.sync();
    };
    join(&mut app, 30);
    assert_eq!(app.client.state().notice, None, "off as it starts");
    let set = |app: &mut App, setting: Setting| {
        let _ = app.settings_apply(settings::Event::Pref(Pref::ChannelExtras(setting)));
    };
    let count = channel_extras_page::JOIN_RUSH_COUNT.to_owned();
    set(&mut app, Setting::Text(count, "40".into()));
    set(&mut app, Setting::On(ChannelExtras::JoinRush, true));
    assert_eq!(channel_extras_page::join_rush(&app.layout.prefs), Some(40));
    join(&mut app, 5);
    assert_eq!(app.client.state().notice, None);
    join(&mut app, 5);
    let told = app.client.state().notice.clone().expect("a line");
    assert!(told.ends_with(": 40 in the last minute."), "{told}");
    set(&mut app, Setting::On(ChannelExtras::JoinRush, false));
    assert_eq!(channel_extras_page::join_rush(&app.layout.prefs), None);
}
