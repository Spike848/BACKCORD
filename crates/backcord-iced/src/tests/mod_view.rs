//! Mod View: Open in Mod View in a member's menu for those who moderate,
//! its window filling with what Discord found, its roles and buttons
//! acting on the member, and Escape closing it.

use backcord_core::{
    application::Action,
    backcord_discord::ready::permission,
    chat::{
        Command, DiscordCommand, Event as CoreEvent, JoinMethod, ListedMember, MemberChange,
        ModViewMessage, ModViewMessages, RoleMember,
    },
};
use iced::Point;

use super::{interact, present, server::discord_server, shows};
use crate::app::{App, Message};

const SERVER: &str = "discord:10";
const GENERAL: &str = "discord:10:11";
const EVE: &str = "50";

/// The open menu's labels.
fn labels(app: &App) -> Vec<String> {
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

/// Chooses the open menu's row reading `label`.
fn choose(app: &mut App, label: &str) {
    crate::menu_folds::unfold_all(app);
    let at = labels(app)
        .iter()
        .position(|row| row == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(app)));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
}

/// The window on the server with #general open, Alice's Mods kicking,
/// managing roles and the server, over Helpers.
fn in_general(bits: u64) -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(0, |server, marks| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": bits.to_string()}),
        );
        server.put_role(
            &serde_json::json!({"id": "30", "name": "Helpers", "position": 1,
            "permissions": "0"}),
        );
        marks.roles = vec!["20".into()];
    });
    app.client.app.state.selected = Some(GENERAL.into());
    let _ = app.sync();
    (app, folder)
}

fn open_menu(app: &mut App) {
    let _ = crate::person_menu::open_person_menu(
        app,
        EVE,
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
}

fn eve() -> ListedMember {
    ListedMember {
        person: RoleMember {
            id: EVE.into(),
            name: "Eve".into(),
            username: Some("eve".into()),
            avatar: String::new(),
        },
        roles: vec![],
        joined: backcord_core::clock::now_ms() - 3 * 86_400_000,
        timed_out_until: 0,
        unusual_dms: true,
        spammer: false,
        quarantined: false,
        pending: false,
        bypassed: false,
        joined_by: JoinMethod::Invite("abc123".into()),
        bot: false,
    }
}

#[test]
fn a_moderators_member_menu_opens_mod_view_with_what_discord_found() {
    let (mut app, _folder) =
        in_general(permission::KICK_MEMBERS | permission::MANAGE_ROLES | permission::MANAGE_GUILD);
    open_menu(&mut app);
    app.client.sent.clear();
    choose(&mut app, "Open in Mod View");
    assert!(app.client.state().mod_view.is_some());
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::ModView { server, user })
            if server == SERVER && user == EVE
    )));
    assert!(shows(&app, "Mod View"));
    assert!(shows(&app, "Discord Join Date"));
    assert!(shows(&app, "Loading…"));

    app.client.apply(CoreEvent::ModViewLoaded {
        server: SERVER.into(),
        user: EVE.into(),
        member: Ok(Some(eve())),
        messages: Ok(ModViewMessages {
            total: 2,
            recent: vec![ModViewMessage {
                room: GENERAL.into(),
                item: "e:5".into(),
                body: "hello there".into(),
                time: "12:00".into(),
                files: 0,
            }],
        }),
    });
    let _ = app.sync();
    for words in [
        "Eve",
        "abc123",
        "Unusual DM Activity",
        "No Roles",
        "Add Role",
        "No Mod Permissions",
        "SERVER ACTIVITY",
        "hello there",
        "Kick",
        "Message",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Ban"), "Alice may not ban");

    // Add Role offers the roles she may give.
    let _ = app.update(Message::ModView(crate::mod_view::Event::AddRole));
    assert_eq!(labels(&app), ["Helpers"]);
    // The menu has the arrows, not Mod View under it.
    if let Some(menu) = &mut app.win.menu {
        menu.lit = None;
    }
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
        Default::default(),
    ));
    assert_eq!(app.win.menu.as_ref().expect("still open").lit, Some(0));
    app.client.sent.clear();
    choose(&mut app, "Helpers");
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Member {
            user,
            change: MemberChange::Role { role, add: true },
            ..
        }) if user == EVE && role == "30"
    )));

    // Kick asks first, over it.
    // Its box stays ticked in the menu, which Escape closes first.
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        Default::default(),
    ));
    assert!(app.win.menu.is_none());
    assert!(app.client.state().mod_view.is_some());
    interact(&mut app, |ui| {
        ui.click("Kick").expect("Kick");
    });
    assert!(app.client.state().person_dialog.is_some());
    app.client.dispatch(Action::ClosePersonDialog);

    // A message of theirs opens where it is, and Mod View closes.
    interact(&mut app, |ui| {
        ui.click("hello there").expect("their message");
    });
    assert!(app.client.state().mod_view.is_none());
}

/// With View Audit Log, what moderators did to them shows under it all, and
/// in a server with rules, whether they agreed to them.
#[test]
fn mod_view_lists_what_moderators_did_to_them() {
    use backcord_core::chat::{AuditEntry, AuditLog, AuditQuery, AuditUser};
    let (mut app, _folder) = discord_server(0, |server, marks| {
        server.rules_gate = true;
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (permission::KICK_MEMBERS | permission::VIEW_AUDIT_LOG).to_string()}),
        );
        marks.roles = vec!["20".into()];
    });
    app.client.app.state.selected = Some(GENERAL.into());
    app.client.sent.clear();
    app.client.dispatch(Action::OpenModView {
        place: GENERAL.into(),
        user: EVE.into(),
    });
    let query = AuditQuery {
        target: Some(EVE.into()),
        ..AuditQuery::default()
    };
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::AuditLog { server, query: asked })
            if server == SERVER && *asked == query
    )));
    app.client.apply(CoreEvent::ModViewLoaded {
        server: SERVER.into(),
        user: EVE.into(),
        member: Ok(Some(ListedMember {
            pending: true,
            ..eve()
        })),
        messages: Err("Discord didn't send their messages".into()),
    });
    let user = |name: &str| AuditUser {
        name: name.into(),
        avatar: String::new(),
    };
    app.client.apply(CoreEvent::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(AuditLog {
            entries: vec![AuditEntry {
                id: "1400000000000000000".into(),
                action: 20,
                target: Some(EVE.into()),
                user: Some("1".into()),
                reason: Some("Enough".into()),
                changes: vec![],
                options: serde_json::Value::Null,
            }],
            users: [
                ("1".to_owned(), user("alice")),
                (EVE.to_owned(), user("eve")),
            ]
            .into(),
            names: Default::default(),
        }),
    });
    let _ = app.sync();
    for words in ["Agreed to Rules", "Not yet", "MODERATOR ACTION LOG"] {
        assert!(present(&app, words), "{words}");
    }
    let shown = app.client.state().mod_view.as_ref().expect("Mod View");
    let rows = shown
        .actions
        .as_ref()
        .and_then(backcord_core::application::Fetched::found)
        .expect("the log");
    assert_eq!((rows.len(), rows[0].action), (1, 20));
}

#[test]
fn escape_closes_it_and_without_moderation_no_menu_offers_it() {
    let (mut app, _folder) = in_general(permission::KICK_MEMBERS);
    app.client.dispatch(Action::OpenModView {
        place: GENERAL.into(),
        user: EVE.into(),
    });
    let _ = app.sync();
    // Without Manage Server, how they joined is hidden.
    app.client.apply(CoreEvent::ModViewLoaded {
        server: SERVER.into(),
        user: EVE.into(),
        member: Ok(Some(eve())),
        messages: Err("Discord didn't send their messages".into()),
    });
    let _ = app.sync();
    assert!(shows(&app, "Hidden"));
    assert!(!shows(&app, "abc123"));
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        Default::default(),
    ));
    assert!(app.client.state().mod_view.is_none());

    let (mut app, _folder) = in_general(permission::SEND_MESSAGES);
    open_menu(&mut app);
    assert!(!labels(&app).iter().any(|label| label == "Open in Mod View"));
}
