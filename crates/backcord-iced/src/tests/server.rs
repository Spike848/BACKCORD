//! A Discord server's settings: the settings opening from the server's menu
//! and holding their changes until saved, Roles locking what ranks above
//! this account and the permissions it lacks, a role dragged by its handle
//! moving, and Moderation's, People's and Expression's pages and Delete
//! Server as Discord's show them. [`discord_server`] builds the window on
//! such a server for any test that needs one.

use std::sync::Arc;

use backcord_core::{
    application::{PermissionLock, RoleLock, RoleStyle, SettingsPage},
    backcord_discord::{
        marked::{MarkedServer, ServerMarks},
        notifications::Notifications,
        ready::{self, permission},
        service::{Snapshot, Status},
    },
    chat::{Event, RoleDetail, ServerProfile, ServerRoles, ServerSettingsPage, SettingsSection},
};
use iced::{
    Point,
    keyboard::{self, key},
    mouse,
    widget::Id,
};

use super::{interact, local, present, shows, start};
use crate::app::{App, Message};

/// The server's id in the core.
const SERVER: &str = "discord:10";

/// The window on a Discord server, "10" ("Test"), where Alice, "1", holds
/// @everyone's permissions and `extra` ones: a category "Talk" holding
/// #general and the Lounge, an empty category "Later", and one only Mods
/// see, "Staff". Her settings for the server hide muted channels and
/// suppress role mentions; #general mentions her. `change` is made to the
/// server before the window takes it in.
pub(super) fn discord_server(
    extra: u64,
    change: impl FnOnce(&mut ready::Server, &mut ServerMarks),
) -> (App, tempfile::TempDir) {
    discord_server_as(extra, change, None)
}

/// The apps' commands of the open channel come, and there are none: from now
/// on what starts with a `/` is text, and goes.
pub(super) fn no_app_commands(app: &mut App) {
    use backcord_core::{application::Action, chat::CommandIndex};
    let room = app.client.state().selected.clone().expect("a channel open");
    app.client.dispatch(Action::SetDraft("/".into()));
    let none = serde_json::json!({
        "version": "1", "applications": [], "application_commands": [],
    });
    app.client.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(CommandIndex::parse(&none, false))),
    });
    app.client.dispatch(Action::SetDraft(String::new()));
}

/// `discord_server`, with what READY says of the account.
fn discord_server_as(
    extra: u64,
    change: impl FnOnce(&mut ready::Server, &mut ServerMarks),
    account: Option<backcord_core::backcord_discord::service::Account>,
) -> (App, tempfile::TempDir) {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let bits = |bits: u64| bits.to_string();
    let hidden = serde_json::json!([{"id": "10", "type": 0, "allow": "0",
                                     "deny": bits(permission::VIEW_CHANNEL)}]);
    let mut server = ready::server(&serde_json::json!({
        "id": "10", "owner_id": "99",
        "properties": {"name": "Test", "default_message_notifications": 1},
        "roles": [{"id": "10", "name": "@everyone", "position": 0,
                   "permissions": bits(permission::VIEW_CHANNEL | permission::SEND_MESSAGES | extra)}],
        "channels": [
            {"id": "4", "type": 4, "name": "Talk", "position": 0},
            {"id": "5", "type": 4, "name": "Later", "position": 1},
            {"id": "6", "type": 4, "name": "Staff", "position": 2, "permission_overwrites": hidden},
            {"id": "11", "type": 0, "name": "general", "position": 0, "parent_id": "4"},
            {"id": "14", "type": 2, "name": "Lounge", "position": 1, "parent_id": "4"},
        ],
    }))
    .expect("the server");
    let mut marks = ServerMarks {
        notifications: Arc::new(Notifications {
            hide_muted_channels: true,
            suppress_roles: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let general = server.text_channels[0].id.clone();
    marks
        .channel_mut(&server, &general)
        .expect("#general")
        .mentions = 1;
    change(&mut server, &mut marks);
    app.client.apply(Event::Discord(Arc::new(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer {
            server: Arc::new(server),
            marks: Arc::new(marks),
        }],
        account,
        ..Default::default()
    })));
    // Signed in, as `Connected` leaves it, so the window shows the
    // workspace.
    app.client.app.state.account = Some("1".into());
    let _ = app.sync();
    (app, folder)
}

/// The server's menu, as its name in the sidebar opens it, and Server
/// settings chosen from it.
pub(super) fn open_settings(app: &mut App) {
    let _ = crate::place_menus::open_place_menu(app, SERVER, Point::new(80.0, 44.0), true);
    interact(app, |ui| {
        ui.click("Server settings").expect("Server settings");
    });
    assert!(app.client.state().server_settings.is_some());
}

/// `page` loaded for `section`, as Discord's answer arrives.
pub(super) fn load(app: &mut App, section: SettingsSection, page: ServerSettingsPage) {
    app.client.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section,
        result: Ok(page),
    });
    let _ = app.sync();
}

/// Escape, as the window's keys hand it to the app.
fn escape(app: &mut App) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        Default::default(),
    ));
}

/// The open settings' page.
fn page(app: &App) -> &SettingsPage {
    app.client
        .state()
        .server_settings
        .as_ref()
        .and_then(|settings| settings.page.as_ref())
        .expect("a page")
}

#[test]
fn server_settings_open_from_the_menu_and_hold_their_changes_until_saved() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    open_settings(&mut app);
    for page in [
        "Server Profile",
        "Engagement",
        "Boost Perks",
        "Members",
        "Invites",
        "Safety Setup",
    ] {
        assert!(shows(&app, page), "{page}");
    }
    assert!(!shows(&app, "Roles"), "not without Manage Roles");
    assert!(shows(&app, "Loading..."));

    load(
        &mut app,
        SettingsSection::Profile,
        ServerSettingsPage::Profile(ServerProfile {
            name: "Test".into(),
            description: "Hi\nthere\nin\nfive\nlines".into(),
            ..Default::default()
        }),
    );
    assert!(!shows(&app, "Loading..."));
    match page(&app) {
        SettingsPage::Profile(page) => assert!(page.description.starts_with("Hi")),
        _ => panic!("not Server Profile"),
    }
    for words in ["Change Server Icon", "Add emoji for trait 1"] {
        assert!(super::tabs_to(&app, words), "Tab reaches {words}");
    }
    // Its description stays in its 96 px box, over what's left under it.
    interact(&mut app, |ui| {
        let field = ui.find(Id::new("server-description")).expect("the field");
        let left = ui.find("278 left").expect("what's left");
        let (field, left) = (field.bounds(), left.bounds());
        assert!(field.height <= 96.0, "{field:?}");
        assert!(field.y + field.height <= left.y, "{field:?} over {left:?}");
    });
    assert!(!shows(&app, "Save Changes"));

    // Typing shows the bar; closing then keeps the settings open.
    interact(&mut app, |ui| {
        ui.click(Id::new("server-name")).expect("the name's field");
        for _ in 0.."est".len() {
            ui.tap_key(keyboard::Key::Named(key::Named::Backspace));
        }
    });
    assert!(shows(&app, "Save Changes"));
    assert!(shows(
        &app,
        "The server name must be between 2 and 100 characters."
    ));
    escape(&mut app);
    assert!(app.client.state().server_settings.is_some(), "held open");

    // Reset puts Discord's back, and closing closes.
    interact(&mut app, |ui| {
        ui.click("Reset").expect("Reset");
    });
    assert!(!shows(&app, "Save Changes"));
    escape(&mut app);
    assert!(app.client.state().server_settings.is_none());
}

#[test]
fn roles_lock_what_ranks_above_her_and_the_permissions_she_lacks() {
    // She holds Staff, which may kick.
    let (mut app, _folder) = discord_server(permission::MANAGE_ROLES, |server, marks| {
        marks.roles = vec!["20".into()];
        Arc::make_mut(&mut server.role_positions).insert("20".into(), 2);
        Arc::make_mut(&mut server.roles).insert("20".into(), permission::KICK_MEMBERS);
    });
    let role = |id: &str, name: &str, position: i64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    open_settings(&mut app);
    assert!(shows(&app, "Members") && shows(&app, "Roles"));
    assert!(!shows(&app, "Server Profile"));
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("40", "Leads", 3),
                role("20", "Staff", 2),
                role("30", "Crew", 1),
                role("10", "@everyone", 0),
            ],
            ..Default::default()
        }),
    );
    assert!(shows(&app, "Roles – 3"));
    for name in ["Leads", "Staff", "Crew"] {
        assert!(shows(&app, name), "{name}");
    }
    let rules = app.client.app.role_rules(SERVER);
    let locks: Vec<_> = [("40", 3), ("20", 2), ("30", 1)]
        .map(|(id, position)| rules.lock(id, position))
        .into();
    assert_eq!(
        locks,
        [Some(RoleLock::Higher), Some(RoleLock::Highest), None]
    );
    assert_eq!(
        crate::server_settings::roles::lock_text(rules.lock("20", 2)),
        "Role is locked because it is your highest ranked role. Please ask a higher rank or Server Owner for help."
    );

    // Crew's permissions: Kick Members is hers to give, Administrator not.
    interact(&mut app, |ui| {
        ui.click("Crew").expect("Crew's row");
    });
    // Its tabs and its colours are the keyboard's too.
    for words in ["Permissions", "Links", "Custom Color"] {
        assert!(super::tabs_to(&app, words), "Tab reaches {words}");
    }
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("the Permissions tab");
    });
    // Far down its list, past the window's foot.
    assert!(present(&app, "Administrator"));
    let on = |app: &App, bit: u64| match page(app) {
        SettingsPage::Roles(page) => page.open.as_ref().expect("Crew open").permissions & bit != 0,
        _ => panic!("not Roles"),
    };
    let rules = app.client.app.role_rules(SERVER);
    assert_eq!(
        rules.permission_lock("30", permission::ADMINISTRATOR, false),
        Some(PermissionLock::NotHeld)
    );
    assert_eq!(
        rules.permission_lock("30", permission::KICK_MEMBERS, false),
        None
    );
    // The search brings it into view, at the foot of the list.
    let search = |app: &mut App, words: &str| {
        let typed = match page(app) {
            SettingsPage::Roles(page) => page.permission_search.chars().count(),
            _ => 0,
        };
        interact(app, |ui| {
            ui.click(Id::new("role-permission-search"))
                .expect("the search");
            for _ in 0..typed {
                ui.tap_key(keyboard::Key::Named(key::Named::Backspace));
            }
            ui.typewrite(words);
        });
    };
    search(&mut app, "administrator");
    interact(&mut app, |ui| {
        ui.click("Administrator").expect("Administrator");
    });
    assert!(!on(&app, permission::ADMINISTRATOR), "locked");
    assert!(!shows(&app, "Save Changes"));
    search(&mut app, "kick");
    interact(&mut app, |ui| {
        ui.click("Kick, Approve, and Reject Members")
            .expect("Kick Members");
    });
    assert!(on(&app, permission::KICK_MEMBERS));
    assert!(shows(&app, "Save Changes"));
    // Kicking is elevated: Discord's warning names it.
    assert!(shows(
        &app,
        "This role has potentially dangerous permissions: Kick, Approve, and Reject Members."
    ));

    // Display's Role Style: only Solid without the server's boosts.
    interact(&mut app, |ui| {
        ui.click("Display").expect("the Display tab");
    });
    assert!(shows(&app, "Role Style"));
    assert!(shows(&app, "Unlock new role styles with Boosting."));
    assert!(present(&app, "rocks are really old"));
    // The other roles stay beside the editor.
    assert!(shows(&app, "Back") && shows(&app, "Leads") && shows(&app, "@everyone"));
    interact(&mut app, |ui| {
        ui.click("Holographic").expect("Holographic");
    });
    let style = |app: &App| match page(app) {
        SettingsPage::Roles(page) => page.open.as_ref().expect("Crew open").style(),
        _ => panic!("not Roles"),
    };
    assert_eq!(style(&app), RoleStyle::Solid);

    // Links lists Crew's requirements, with Clear all.
    interact(&mut app, |ui| {
        ui.click("Links").expect("the Links tab");
    });
    assert!(shows(&app, "Create Linked Role"));
    app.client.apply(Event::RoleLinks {
        server: SERVER.into(),
        role: "30".into(),
        result: Ok(vec![vec![backcord_core::chat::RoleLink {
            connection: "Twitch".into(),
            test: Some("account_age ≥ 30".into()),
        }]]),
    });
    let _ = app.sync();
    assert!(shows(&app, "Twitch") && shows(&app, "account_age ≥ 30"));
    assert!(shows(&app, "Requirements") && shows(&app, "Clear all"));
}

#[test]
fn a_role_dragged_by_its_handle_moves_in_the_list() {
    // Her own server: every role may move.
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    let role = |id: &str, name: &str, position: i64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("40", "Leads", 3),
                role("20", "Staff", 2),
                role("30", "Crew", 1),
                role("10", "@everyone", 0),
            ],
            ..Default::default()
        }),
    );
    let names = |app: &App| -> Vec<String> {
        match page(app) {
            SettingsPage::Roles(page) => {
                page.listed().iter().map(|role| role.name.clone()).collect()
            }
            _ => panic!("not Roles"),
        }
    };
    assert_eq!(names(&app), ["Leads", "Staff", "Crew"]);
    // Crew taken by its handle, at the row's left, and let go on Leads.
    interact(&mut app, |ui| {
        let leads = text_bounds(ui, "Leads");
        let crew = text_bounds(ui, "Crew");
        let handle = leads.x - 54.0;
        ui.point_at(Point::new(handle, crew.center_y()));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let to = Point::new(handle, leads.center_y());
        ui.point_at(to);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
            position: to,
        })]);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
    });
    assert_eq!(names(&app), ["Crew", "Leads", "Staff"]);
    assert!(shows(&app, "Save Changes"));
}

/// Of many roles only those in view are built, others as the list is
/// scrolled, and one is dragged past them all the same.
#[test]
fn a_long_list_of_roles_builds_those_in_view_and_drags_past_them() {
    use crate::{
        server_settings::{Event as Settings, roles::Event as Roles},
        sync::Scroll,
    };
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    let mut roles: Vec<RoleDetail> = (0..200)
        .map(|n| RoleDetail {
            id: (1000 + n).to_string(),
            name: format!("Rank {n}"),
            position: 200 - n,
            ..Default::default()
        })
        .collect();
    roles.push(RoleDetail {
        id: "10".into(),
        name: "@everyone".into(),
        ..Default::default()
    });
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles,
            ..Default::default()
        }),
    );
    let built = |app: &mut App, name: &str| {
        let mut found = false;
        interact(app, |ui| found = ui.find(name).is_ok());
        found
    };
    assert!(built(&mut app, "Rank 1") && !built(&mut app, "Rank 150"));
    // The wheel over the list says where it is, before its rows end.
    interact(&mut app, |ui| {
        let over = text_bounds(ui, "Rank 0").center();
        ui.point_at(over);
        for _ in 0..100 {
            ui.simulate([
                iced::Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -20.0 },
                }),
                iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
            ]);
        }
    });
    assert!(!built(&mut app, "Rank 0"), "scrolled past");
    let seen = |offset| {
        let part = Scroll {
            offset,
            height: 600.0,
        };
        Message::ServerSettings(Settings::RoleLocal(Roles::ListSeen(part)))
    };
    let _ = app.update(seen(150.0 * 61.0));
    assert!(built(&mut app, "Rank 150") && !built(&mut app, "Rank 100"));
    // The one being dragged stays, wherever the list is.
    let lifted =
        |role: Option<String>| Message::ServerSettings(Settings::RoleLocal(Roles::Lifted(role)));
    let _ = app.update(lifted(Some("1001".into())));
    assert!(built(&mut app, "Rank 1"));
    let _ = app.update(lifted(None));
    let _ = app.update(seen(0.0));

    interact(&mut app, |ui| {
        let second = text_bounds(ui, "Rank 1");
        let handle = second.x - 54.0;
        ui.point_at(Point::new(handle, second.center_y()));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let to = Point::new(handle, second.center_y() + 150.0 * 61.0);
        ui.point_at(to);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
            position: to,
        })]);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
    });
    let SettingsPage::Roles(page) = page(&app) else {
        panic!("not Roles");
    };
    assert_eq!(page.order[151], "1001");
    assert_eq!(page.order[1], "1002");
}

#[test]
fn a_roles_menu_opens_on_a_right_click_and_its_icon_takes_an_emoji_from_the_picker() {
    // Her own server, whose boosts give roles icons.
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1600.0);
    let role = |id: &str, name: &str, position: i64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![role("30", "Crew", 1), role("10", "@everyone", 0)],
            role_icons: true,
            ..Default::default()
        }),
    );
    interact(&mut app, |ui| {
        let crew = text_bounds(ui, "Crew");
        ui.point_at(crew.center());
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Right,
        ))]);
    });
    assert!(shows(&app, "Duplicate Role") && shows(&app, "Copy Role ID"));
    interact(&mut app, |ui| {
        ui.click("Copy Role ID").expect("Copy Role ID");
    });
    assert!(shows(&app, "Copied!"), "the menu says so first");
    let _ = app.update(Message::ServerSettings(
        crate::server_settings::Event::CopiedDone("30".into()),
    ));
    assert!(!shows(&app, "Duplicate Role"), "then closes");
    interact(&mut app, |ui| {
        let crew = text_bounds(ui, "Crew");
        ui.point_at(crew.center());
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Right,
        ))]);
    });
    escape(&mut app);
    assert!(!shows(&app, "Copy Role ID"), "Escape closes the menu alone");

    interact(&mut app, |ui| {
        ui.click("Crew").expect("Crew's row");
    });
    interact(&mut app, |ui| {
        ui.click("Choose Emoji").expect("Choose Emoji");
    });
    assert!(matches!(
        app.win.picker.get().map(|picker| &picker.target),
        Some(crate::picker::Target::RoleIcon(_))
    ));
    escape(&mut app);
    assert!(!app.win.picker.is_open());
    let _ = app.update(crate::server_settings::roles::icon_emoji("🐸".into()));
    match page(&app) {
        SettingsPage::Roles(page) => {
            let draft = page.open.as_ref().expect("Crew open");
            assert_eq!(draft.emoji.as_deref(), Some("🐸"));
        }
        _ => panic!("not Roles"),
    }
    assert!(shows(&app, "Remove Icon"));
}

/// Where the text in view that reads `text` is.
fn text_bounds(ui: &mut iced_test::Simulator<'_, Message>, text: &str) -> iced::Rectangle {
    ui.find(text)
        .expect(text)
        .visible_bounds()
        .expect("in view")
}

/// The open page as Safety Setup.
fn safety(app: &App) -> &backcord_core::application::SafetyPage {
    match page(app) {
        SettingsPage::Safety(page) => page,
        _ => panic!("not Safety Setup"),
    }
}

#[test]
fn moderation_shows_safety_setup_and_bans_as_discords_pages_do() {
    use backcord_core::{
        application::MfaRule,
        chat::{Ban, GuildSettings, RoleMember},
    };
    let (mut app, _folder) = discord_server(
        permission::BAN_MEMBERS | permission::MANAGE_GUILD,
        |_, _| {},
    );
    open_settings(&mut app);
    for page in ["Moderation", "Safety Setup", "Bans"] {
        assert!(shows(&app, page), "{page}");
    }

    // Safety Setup: a Community server's checklist, whose Edit opens a
    // part: Discord's levels there, and the 2FA switch only its owner moves.
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    interact(&mut app, |ui| {
        ui.click("Safety Setup").expect("Safety Setup");
    });
    load(
        &mut app,
        SettingsSection::Safety,
        ServerSettingsPage::Guild(GuildSettings {
            verification_level: 2,
            features: vec!["COMMUNITY".into()],
            ..Default::default()
        }),
    );
    for part in [
        "Raid Protection and CAPTCHA",
        "5 of 5 enabled",
        "Permissions",
        "AutoMod",
    ] {
        assert!(shows(&app, part), "{part}");
    }
    let settings = |event| Message::ServerSettings(event);
    use crate::server_settings::{Drop, Event as Settings, SafetyPart};
    // AutoMod's rules are counted once Discord sends them.
    load(
        &mut app,
        SettingsSection::AutoMod,
        ServerSettingsPage::AutoMod(vec![]),
    );
    assert!(shows(&app, "0 of 5 enabled"));
    let _ = app.update(settings(Settings::Safety(Some(SafetyPart::Messages))));
    // The level chosen in its pill; the others in the dialog it opens.
    assert!(shows(&app, "Back") && shows(&app, "Medium") && !shows(&app, "Highest"));
    {
        let _italian = backcord_iced_kit::i18n::italian_here();
        assert!(shows(&app, "Medio"));
    }
    let _ = app.update(settings(Settings::Drop(Drop::SafetyLevel)));
    for level in ["None", "Low", "Medium", "High", "Highest"] {
        assert!(shows(&app, level), "{level}");
    }
    assert!(
        shows(&app, "This option is not available for Community Servers."),
        "None, not on a Community server"
    );
    assert!(!safety(&app).offers_verification(0) && safety(&app).offers_verification(4));
    assert_eq!(safety(&app).verification(), 2);
    let rule = app.client.app.mfa_rule(SERVER);
    assert_eq!(rule, MfaRule::NotOwner);
    assert_eq!(
        safety(&app).mfa_lock(rule),
        Some(
            "This setting can only be changed by a server owner with 2FA enabled on their account."
        )
    );
    // Choosing one goes to Discord at once, without the bar.
    interact(&mut app, |ui| {
        ui.click("Highest").expect("Highest");
    });
    let saving = app
        .client
        .state()
        .server_settings
        .as_ref()
        .is_some_and(|settings| settings.saving);
    assert!(saving && !shows(&app, "Save Changes"));
    assert_eq!(safety(&app).verification(), 4);
    app.client.apply(Event::ServerSettingsSaved {
        server: SERVER.into(),
        result: Ok(ServerSettingsPage::Guild(GuildSettings {
            verification_level: 4,
            ..Default::default()
        })),
    });
    let _ = app.sync();

    // Bans: the list, and a ban's dialog.
    interact(&mut app, |ui| {
        ui.click("Bans").expect("Bans");
    });
    let ban = |id: &str, name: &str, username: Option<&str>, reason: Option<&str>| Ban {
        user: RoleMember {
            id: id.into(),
            name: name.into(),
            username: username.map(str::to_owned),
            avatar: String::new(),
        },
        reason: reason.map(str::to_owned),
    };
    load(
        &mut app,
        SettingsSection::Bans,
        ServerSettingsPage::Bans(vec![
            ban("5", "Mallory", Some("mallory"), Some("spam")),
            ban("6", "trent", None, None),
        ]),
    );
    for name in ["Server Ban List", "Mallory", "mallory", "trent"] {
        assert!(shows(&app, name), "{name}");
    }
    assert!(!shows(&app, "Page 1 of 1"), "no pager for one page");
    // The search's X shows once something is typed, and empties it.
    let typed = |app: &App| match page(app) {
        SettingsPage::Bans(page) => page.query.clone(),
        _ => panic!("not Bans"),
    };
    let _ = app.update(settings(Settings::Ban(
        backcord_core::application::BanInput::Query("mal".into()),
    )));
    assert_eq!(typed(&app), "mal");
    let _ = app.update(settings(Settings::Ban(
        backcord_core::application::BanInput::Query(String::new()),
    )));
    assert_eq!(typed(&app), "");
    interact(&mut app, |ui| {
        ui.click("trent").expect("trent's row");
    });
    for words in ["Ban Reason", "No reason provided", "Revoke Ban", "Done"] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Done").expect("Done");
    });
    assert!(!shows(&app, "Ban Reason"));
    match page(&app) {
        SettingsPage::Bans(page) => assert!(page.open.is_none()),
        _ => panic!("not Bans"),
    }
}

#[test]
fn bans_builds_the_rows_in_view_and_another_page_starts_at_its_top() {
    use backcord_core::{
        application::BanInput,
        chat::{Ban, RoleMember},
    };

    use crate::{
        server_settings::{Event as Settings, moderation::ban_pictures},
        sync::Scroll,
    };
    let (mut app, _folder) = discord_server(permission::BAN_MEMBERS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Bans").expect("Bans");
    });
    let bans = (0..150)
        .map(|n| Ban {
            user: RoleMember {
                id: format!("{}", 1000 + n),
                name: format!("Banned {n}"),
                username: None,
                avatar: format!("https://cdn/{n}.png"),
            },
            reason: None,
        })
        .collect();
    load(
        &mut app,
        SettingsSection::Bans,
        ServerSettingsPage::Bans(bans),
    );
    assert!(shows(&app, "Banned 0") && shows(&app, "Page 1 of 2"));
    let asked = |scroll| match page(&app) {
        SettingsPage::Bans(page) => ban_pictures(page, scroll, 600.0),
        _ => panic!("not Bans"),
    };
    let scrolled = Scroll {
        offset: 3000.0,
        height: 600.0,
    };
    let (top, further) = (asked(None), asked(Some(scrolled)));
    assert_eq!(top[0], "https://cdn/0.png");
    assert!(top.len() < 30 && further.len() < 30, "not all hundred");
    assert!(further.contains(&"https://cdn/50.png".to_owned()));

    let settings = |event| Message::ServerSettings(event);
    let _ = app.update(settings(Settings::BansScrolled(scrolled)));
    assert!(!shows(&app, "Banned 0"), "scrolled past, not built");
    let _ = app.update(settings(Settings::Ban(BanInput::Page(1))));
    assert!(shows(&app, "Banned 100"), "from its top");
}

#[test]
fn onboarding_questions_are_buttons_or_a_dropdown_and_say_what_they_give() {
    use backcord_core::{
        application::{MembershipDialog, MembershipStep},
        chat::{MemberOption, MemberQuestion, Membership},
    };
    let (mut app, _folder) = discord_server(0, |server, _| {
        let mut roles = (*server.role_names).clone();
        roles.insert("20".into(), "Gamers".into());
        server.role_names = Arc::new(roles);
    });
    let option = |id: String, gives: bool| MemberOption {
        title: format!("Answer {id}"),
        id,
        description: None,
        emoji: None,
        emoji_picture: None,
        channels: if gives { vec!["11".into()] } else { vec![] },
        roles: if gives { vec!["20".into()] } else { vec![] },
    };
    let question = |id: &str, dropdown: bool| MemberQuestion {
        id: id.into(),
        title: format!("Question {id}"),
        single: false,
        required: false,
        dropdown,
        options: vec![
            option(format!("{id}a"), true),
            option(format!("{id}b"), false),
        ],
    };
    app.client.app.state.membership = Some(MembershipDialog {
        server: SERVER.into(),
        name: "Test".into(),
        asked: true,
        form: false,
        loading: false,
        gate: Some(Membership {
            questions: vec![question("1", false), question("2", true)],
            ..Membership::default()
        }),
        step: MembershipStep::Question(0),
        answers: vec![],
        chosen: vec![],
        email_verified: false,
        sending: false,
        error: None,
    });
    let _ = app.sync();
    assert!(shows(&app, "Question 1") && shows(&app, "Answer 1b"));
    interact(&mut app, |ui| {
        ui.click("Answer 1a").expect("a choice");
    });
    for words in [
        "You will be added to #general.",
        "You will also receive the Gamers role.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    // The second question's choices are in a dropdown list.
    assert!(shows(&app, "Question 2") && !shows(&app, "Answer 2b"));
    interact(&mut app, |ui| {
        ui.click("Choose all that apply.").expect("the dropdown");
    });
    interact(&mut app, |ui| {
        ui.click("Answer 2b").expect("a choice in the list");
    });
    assert_eq!(
        app.client.state().membership.as_ref().unwrap().chosen,
        ["1a", "2b"]
    );
    assert!(shows(&app, "1 selected"), "the list stays open, ticked");
}

#[test]
fn an_age_restricted_channel_asks_first_and_the_server_is_remembered() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, folder) = discord_server(0, |server, _| {
        server.text_channels[0].nsfw = true;
    });
    let open = |app: &mut App| {
        app.client
            .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
        app.client
            .dispatch(Action::SelectRoom("discord:10:11".into()));
        let _ = app.sync();
    };
    open(&mut app);
    for words in [
        "Age-Restricted Channel",
        "This channel contains adult content marked as age-restricted. Do you wish to proceed?",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Nope").expect("Nope");
    });
    assert_ne!(
        app.client.state().selected.as_deref(),
        Some("discord:10:11"),
        "Nope leaves the channel"
    );
    assert!(!shows(&app, "Age-Restricted Channel"));

    open(&mut app);
    interact(&mut app, |ui| {
        ui.click("Continue").expect("Continue");
    });
    assert!(!shows(&app, "Age-Restricted Channel"));
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some("discord:10:11")
    );
    let layout: serde_json::Value = serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON");
    assert_eq!(
        layout["age_restricted_servers"],
        serde_json::json!([SERVER])
    );
}

/// Opened from the Favorites it asks all the same: the server is the
/// channel's, not the list's.
#[test]
fn an_age_restricted_favorite_asks_too() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.text_channels[0].nsfw = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.app.state.navigation = Navigation::Favorites;
    assert!(crate::age_gate::view(app.ctx()).is_some());
    let _ = crate::age_gate::update(&mut app, crate::age_gate::Event::Continue);
    assert!(app.layout.age_restricted_servers.contains(SERVER));
    assert!(crate::age_gate::view(app.ctx()).is_none());
}

#[test]
fn a_spoiler_channel_asks_first_and_is_remembered_alone() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, folder) = discord_server(0, |server, _| {
        server.text_channels[0].spoiler = true;
        server.text_channels[0].nsfw = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    // Age-restricted too: that's asked first, then the spoiler.
    assert!(shows(&app, "Age-Restricted Channel"));
    interact(&mut app, |ui| {
        ui.click("Continue").expect("Continue");
    });
    assert!(!shows(&app, "Age-Restricted Channel"));
    for words in [
        "Spoiler Channel",
        "This channel is marked as a spoiler. Do you wish to see it?",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let asks = |app: &App| {
        let state = app.client.state();
        crate::age_gate::asks(state, state.selected_room().expect("the room"), &app.layout)
    };
    assert!(asks(&app));
    interact(&mut app, |ui| {
        ui.click("Continue").expect("Continue");
    });
    assert!(!shows(&app, "Spoiler Channel"));
    assert!(!asks(&app));
    crate::layout::flush(folder.path());
    let layout: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
    )
    .expect("JSON");
    assert_eq!(
        layout["spoiler_channels"],
        serde_json::json!(["discord:10:11"])
    );
}

/// With Show All Channels off, a channel left out that mentions this
/// account shows over the categories, as Discord's client suggests it.
#[test]
fn a_channel_not_followed_that_mentions_her_shows_as_suggested() {
    use backcord_core::application::{Action, Navigation};
    let unfollowed = |follows: bool| {
        let (mut app, folder) = discord_server(0, |server, marks| {
            server.community = true;
            let settings = Arc::make_mut(&mut marks.notifications);
            settings.flags = 1 << 14;
            if follows {
                settings.overrides.entry("11".into()).or_default().flags = 1 << 12;
            }
        });
        app.client
            .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
        let _ = app.sync();
        (app, folder)
    };
    let (app, _folder) = unfollowed(false);
    assert!(shows(&app, "SUGGESTED") && shows(&app, "general"));
    let (app, _folder) = unfollowed(true);
    assert!(!shows(&app, "SUGGESTED") && shows(&app, "general"));
}

/// An account whose age Discord hasn't confirmed can't go on into an
/// age-restricted channel: the gate offers Confirm Age, which starts
/// Discord's age check, in place of Continue.
#[test]
fn an_age_restricted_channel_asks_an_unconfirmed_account_to_confirm_its_age() {
    use backcord_core::{
        application::{Action, Navigation},
        chat::{AccountChange, Command, DiscordCommand},
    };
    let account = backcord_core::backcord_discord::service::Account {
        username: "alice".into(),
        name: "Alice".into(),
        avatar: String::new(),
        decoration: None,
        nameplate: None,
        premium_type: 0,
        mfa_enabled: false,
        has_email: true,
        nsfw_allowed: false,
        nsfw_commands_in_dms: false,
        premium_group: 0,
        reaction_notifications: 0,
        convert_emoticons: true,
        email_verified: true,
        required_action: None,
        typing_style: None,
        auth_session: None,
    };
    let (mut app, _folder) = discord_server_as(
        0,
        |server, _| {
            server.text_channels[0].nsfw = true;
        },
        Some(account),
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    assert!(shows(
        &app,
        "This channel contains adult content marked as age-restricted. Discord shows it once you confirm your age."
    ));
    assert!(!shows(&app, "Continue"));
    interact(&mut app, |ui| {
        ui.click("Confirm Age").expect("Confirm Age");
    });
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::ChangeAccount(AccountChange::VerifyAge))
        )),
        "Discord's age check is asked for"
    );
}

#[test]
fn automod_lists_its_rules_and_makes_a_kind_still_free() {
    use backcord_core::{
        application::{Action, AutomodInput},
        chat::{AutomodAction, AutomodDid, AutomodKind, AutomodRule},
    };
    let rule = |id: &str, name: &str, kind| AutomodRule {
        id: id.into(),
        name: name.into(),
        kind,
        enabled: true,
        keywords: vec![],
        regex: vec![],
        allowed: vec![],
        presets: vec![],
        mention_limit: 20,
        raid_protection: false,
        actions: vec![AutomodAction::Block { message: None }],
        exempt_roles: vec![],
        exempt_channels: vec![],
    };
    let automod = |app: &App| match page(app) {
        SettingsPage::AutoMod(page) => page.clone(),
        _ => panic!("not AutoMod"),
    };
    let (mut app, _folder) = discord_server(
        permission::MANAGE_GUILD | permission::MODERATE_MEMBERS,
        |_, _| {},
    );
    open_settings(&mut app);
    for page in ["Moderation", "Safety Setup", "AutoMod"] {
        assert!(shows(&app, page), "{page}");
    }
    interact(&mut app, |ui| {
        ui.click("AutoMod").expect("AutoMod");
    });
    // A timeout set elsewhere, of a length the form's list hasn't.
    let mut words = rule("901", "Words", AutomodKind::Keyword);
    words.keywords = vec!["bad".into()];
    words.actions = vec![AutomodAction::Timeout { seconds: 7200 }];
    load(
        &mut app,
        SettingsSection::AutoMod,
        ServerSettingsPage::AutoMod(vec![rule("900", "No spam", AutomodKind::Spam), words]),
    );
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2000.0);
    assert!(shows(&app, "2 hours"), "on its card");
    for words in [
        "Members",
        "Block Words in Member Profile Names",
        "Set Up",
        "block member interactions",
        "Content",
        "No spam",
        "Words",
        "block message",
        "Create Block Custom Words",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    for words in ["No spam", "Create Block Custom Words"] {
        assert!(super::tabs_to(&app, words), "Tab reaches {words}");
    }
    assert!(
        !shows(&app, "Block Suspected Spam Content"),
        "the server has its spam rule"
    );

    // Set Up opens the form in the kind's place.
    app.client.dispatch(Action::Automod(AutomodInput::Kind(
        AutomodKind::MentionSpam,
    )));
    let _ = app.sync();
    assert!(shows(&app, "Words"), "the other rules stay");
    for words in [
        "Rule Name",
        "Configure limits",
        "Unique mentions (role + user) per message",
        "Enable mention raid detection",
        "Choose a response",
        "Block message",
        "Timeout member",
        "Allow certain roles or channels (optional)",
        "Roles (0)",
        "Channels (0)",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Choose your words"), "not for mentions");
    interact(&mut app, |ui| {
        ui.click("Roles (0)").expect("the exempt roles' list");
    });
    app.client
        .dispatch(Action::Automod(AutomodInput::ExemptRole("77".into())));
    let _ = app.sync();
    assert!(shows(&app, "Roles (1)"), "a role exempt");
    interact(&mut app, |ui| {
        ui.click("Timeout member").expect("Timeout member");
    });
    assert!(shows(&app, "60 seconds"), "the timeout's length");
    app.client.dispatch(Action::Automod(AutomodInput::Save));
    let _ = app.sync();
    let form = automod(&app).form.expect("the form");
    assert!(form.saving);
    let made = form.rule();
    assert!(
        made.actions
            .contains(&AutomodAction::Timeout { seconds: 60 })
    );
    assert_eq!(made.exempt_roles, ["77"]);
    let mut made = rule("902", "Mentions", AutomodKind::MentionSpam);
    made.enabled = false;
    app.client.apply(Event::AutomodDone {
        server: SERVER.into(),
        did: AutomodDid::Created,
        result: Ok(Some(Box::new(made))),
    });
    let _ = app.sync();
    assert!(automod(&app).form.is_none());
    assert!(shows(&app, "Mentions") && !shows(&app, "Block Mention Spam"));

    // More's Delete Rule asks first, and Escape takes the question back.
    let act = |app: &mut App, input| {
        app.client.dispatch(Action::Automod(input));
        let _ = app.sync();
    };
    act(&mut app, AutomodInput::Menu("900".into()));
    assert!(automod(&app).picking);
    act(&mut app, AutomodInput::Delete("900".into()));
    for words in [
        "Remove Rule",
        "Are you sure you want to remove the \"No spam\" AutoMod rule?",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    escape(&mut app);
    let _ = app.sync();
    assert!(!shows(&app, "Remove Rule"));
    assert_eq!(automod(&app).rules.len(), 3);

    act(&mut app, AutomodInput::Edit("901".into()));
    assert!(shows(&app, "2 hours"), "in its form too");
    let form = automod(&app).form.expect("the form");
    assert_eq!(form.timeout_seconds, 7200);
}

/// Discord takes a timeout only from someone with Timeout Members.
#[test]
fn an_automod_timeout_waits_for_timeout_members() {
    use backcord_core::{
        application::{Action, AutomodInput},
        chat::AutomodKind,
    };
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("AutoMod").expect("AutoMod");
    });
    load(
        &mut app,
        SettingsSection::AutoMod,
        ServerSettingsPage::AutoMod(vec![]),
    );
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2000.0);
    app.client.dispatch(Action::Automod(AutomodInput::Kind(
        AutomodKind::MentionSpam,
    )));
    let _ = app.sync();
    assert!(shows(
        &app,
        "You need the Timeout Members permission to choose this."
    ));
    interact(&mut app, |ui| {
        ui.click("Timeout member").expect("Timeout member");
    });
    assert!(!shows(&app, "60 seconds"), "it can't be ticked");
}

/// Older entries come once the log is scrolled to its end, not before.
#[test]
fn audit_logs_end_asks_for_older_entries() {
    use backcord_core::chat::{AuditEntry, AuditLog};
    let (mut app, _folder) = discord_server(permission::VIEW_AUDIT_LOG, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Audit Log").expect("Audit Log");
    });
    let now = backcord_core::clock::now_ms();
    let entries = (1..=50_u64)
        .map(|n| AuditEntry {
            id: (((now - n * 60_000) - 1_420_070_400_000) << 22).to_string(),
            action: 20,
            target: Some(format!("{}", 100 + n)),
            user: Some("1".into()),
            ..Default::default()
        })
        .collect();
    load(
        &mut app,
        SettingsSection::AuditLog,
        ServerSettingsPage::AuditLog(AuditLog {
            entries,
            ..Default::default()
        }),
    );
    let fetching = |app: &App| match page(app) {
        SettingsPage::AuditLog(page) => page.fetching(),
        _ => panic!("not Audit Log"),
    };
    let scroll = |app: &mut App, pixels: f32| {
        let frame = app.shell.frame;
        interact(app, |ui| {
            ui.point_at(Point::new(frame.width / 2.0 + 100.0, frame.height * 0.7));
            ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))]);
            ui.simulate(crate::widgets::swipe(pixels));
        });
    };
    scroll(&mut app, -100.0);
    assert!(!fetching(&app), "not at its end");
    scroll(&mut app, -20_000.0);
    assert!(fetching(&app));
}

#[test]
fn audit_log_shows_rows_that_open_their_numbered_lines() {
    use backcord_core::chat::{AuditEntry, AuditLog, AuditUser};
    let (mut app, _folder) = discord_server(permission::VIEW_AUDIT_LOG, |_, _| {});
    open_settings(&mut app);
    for page in ["Moderation", "Audit Log", "Bans"] {
        assert!(shows(&app, page), "{page}");
    }
    interact(&mut app, |ui| {
        ui.click("Audit Log").expect("Audit Log");
    });
    // A kick a minute ago, with its reason, and an unban without lines.
    let now = backcord_core::clock::now_ms();
    let id = |ago_ms: u64| (((now - ago_ms) - 1_420_070_400_000) << 22).to_string();
    let entry = |id: String, action: u16, reason: Option<&str>| AuditEntry {
        id,
        action,
        target: Some("5".into()),
        user: Some("1".into()),
        reason: reason.map(str::to_owned),
        ..Default::default()
    };
    load(
        &mut app,
        SettingsSection::AuditLog,
        ServerSettingsPage::AuditLog(AuditLog {
            entries: vec![
                entry(id(60_000), 20, Some("spam")),
                entry(id(120_000), 23, None),
            ],
            users: [("1", "alice"), ("5", "mallory")]
                .into_iter()
                .map(|(id, name)| {
                    let user = AuditUser {
                        name: name.into(),
                        avatar: String::new(),
                    };
                    (id.to_owned(), user)
                })
                .collect(),
            names: Default::default(),
        }),
    );
    let log = |app: &App| match page(app) {
        SettingsPage::AuditLog(page) => page.clone(),
        _ => panic!("not Audit Log"),
    };
    assert_eq!(log(&app).rows.len(), 2);
    assert!(shows(&app, "All Users") && shows(&app, "All Actions"));
    // Tab reaches the two filters and a row that opens.
    for words in ["All Users", "All Actions", "day at "] {
        assert!(super::tabs_to(&app, words), "{words}");
    }
    // A minute ago: yesterday's in the first minute after midnight. The
    // kick is the newest, the first row.
    let when = |app: &mut App| {
        let mut at = None;
        interact(app, |ui| {
            let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
                if let iced_test::selector::Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } = candidate
                    && at.is_none()
                    && (content.starts_with("Today at ") || content.starts_with("Yesterday at "))
                {
                    at = Some(bounds.center());
                }
                None::<()>
            });
        });
        at.expect("when the kick was")
    };
    when(&mut app);
    assert!(!shows(&app, "01—"));

    // The row opens on a click, its lines numbered.
    let at = when(&mut app);
    interact(&mut app, |ui| {
        ui.point_at(at);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
    });
    assert_eq!(log(&app).open, Some(0));
    assert!(shows(&app, "01—"));

    // The user filter lists who's in the log.
    interact(&mut app, |ui| {
        ui.click("All Users").expect("the user filter");
    });
    assert!(shows(&app, "alice"));
    // Its search leaves only the names that hold what's typed.
    let search = |app: &mut App, words: &str| {
        let _ = app.update(Message::ServerSettings(
            crate::server_settings::Event::Filter(words.into()),
        ));
    };
    search(&mut app, "ALI");
    assert!(shows(&app, "alice"));
    search(&mut app, "zed");
    assert!(!shows(&app, "alice") && shows(&app, "No results found"));
    interact(&mut app, |ui| {
        ui.click("All Users").expect("the user filter");
    });

    // Filtering by Create Channel asks Discord from the newest.
    interact(&mut app, |ui| {
        ui.click("All Actions").expect("the action filter");
    });
    assert!(shows(&app, "Create Channel"), "opened unsearched");
    search(&mut app, "kick");
    assert!(shows(&app, "Kick Member") && !shows(&app, "Create Channel"));
    search(&mut app, "");
    interact(&mut app, |ui| {
        ui.click("Create Channel").expect("Create Channel");
    });
    let filtered = log(&app);
    assert!(filtered.fetching() && filtered.rows.is_empty());
    assert_eq!(filtered.action, Some(10));
    assert!(shows(&app, "Loading..."));
}

#[test]
fn members_and_invites_list_as_discords_pages_do() {
    use backcord_core::{
        application::{InviteInput, MembersPage},
        chat::{GuildSettings, JoinMethod, ListedMember, RoleMember, ServerInvite},
    };

    use crate::server_settings::{Event as Settings, people};
    let (mut app, _folder) = discord_server(
        permission::KICK_MEMBERS | permission::MANAGE_GUILD | permission::CREATE_INSTANT_INVITE,
        |server, _| {
            server.put_role(
                &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                                "color": 0x3498db, "permissions": "0"}),
            );
            server.put_role(
                &serde_json::json!({"id": "30", "name": "Helpers", "position": 1,
                                                "permissions": "0"}),
            );
        },
    );
    open_settings(&mut app);
    for page in ["People", "Members", "Invites"] {
        assert!(shows(&app, page), "{page}");
    }

    // Members: a moderator joined three days ago, timed out, and someone
    // whose join Discord doesn't know.
    // The page's row in the settings: the channel list under them has a
    // Members of its own, drawn before it.
    interact(&mut app, |ui| {
        let mut at = None;
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text { content, .. } = &candidate
                && *content == "Members"
            {
                at = candidate.visible_bounds().map(|bounds| bounds.center());
            }
            None::<()>
        });
        ui.point_at(at.expect("Members"));
        ui.simulate(iced_test::simulator::click());
    });
    let now = backcord_core::clock::now_ms();
    let member = |id: &str, name: &str, roles: &[&str], joined_by| ListedMember {
        person: RoleMember {
            id: id.into(),
            name: name.into(),
            username: Some(name.to_lowercase()),
            avatar: String::new(),
        },
        roles: roles.iter().map(|role| (*role).to_owned()).collect(),
        joined: now - 3 * 86_400_000,
        timed_out_until: 0,
        unusual_dms: false,
        spammer: false,
        quarantined: false,
        pending: false,
        bypassed: false,
        joined_by,
        bot: false,
    };
    let mut mod_ = member(
        "1400000000000000005",
        "Mallory",
        &["30", "20"],
        JoinMethod::Invite("abc".into()),
    );
    mod_.timed_out_until = now + 3_660_000;
    load(
        &mut app,
        SettingsSection::Members,
        ServerSettingsPage::Members {
            members: vec![mod_, member("6", "trent", &[], JoinMethod::Unknown)],
            total: Some(2),
        },
    );
    for words in [
        "Recent Members",
        "Join Method",
        "Joined Discord",
        "Mallory",
        "mallory",
        "Mods",
        "+1",
        "3 days ago",
        "abc",
        "trent",
        "Unknown",
        "Showing 2 members",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    fn members(app: &App) -> &MembersPage {
        match page(app) {
            SettingsPage::Members(page) => page,
            _ => panic!("not Members"),
        }
    }
    // A click opens a member's profile.
    interact(&mut app, |ui| {
        ui.click("trent").expect("trent's row");
    });
    let shown = app
        .client
        .state()
        .profile
        .as_ref()
        .map(|shown| shown.profile.id.clone());
    assert_eq!(shown.as_deref(), Some("6"));
    escape(&mut app);
    assert!(
        app.client.state().profile.is_none(),
        "the profile closes first"
    );
    assert!(app.client.state().server_settings.is_some());

    // The search goes once the typing settles, the last typing's only.
    interact(&mut app, |ui| {
        ui.click(Id::new("members-search")).expect("the search");
        ui.typewrite("mal");
    });
    let settled = |app: &mut App, typing| {
        let _ = app.update(Message::ServerSettings(Settings::MemberLocal(
            people::Event::Settled(typing),
        )));
    };
    settled(&mut app, 2);
    assert!(members(&app).text.is_empty(), "not while typing");
    settled(&mut app, 3);
    assert_eq!(members(&app).text, "mal");
    assert!(shows(&app, "Search Results"));

    // An order starts again, from Sort's menu.
    interact(&mut app, |ui| {
        ui.click("Sort").expect("Sort");
    });
    assert!(shows(&app, "Member Since (Newest first)"));
    interact(&mut app, |ui| {
        ui.click("Member Since (Oldest first)")
            .expect("Oldest first");
    });
    let sorted = members(&app);
    assert!(sorted.fetching() && sorted.members.is_empty() && sorted.sort == 2);
    assert!(shows(&app, "Showing ... members"));

    // Signals' heading opens its filter, which stays open while ticked.
    interact(&mut app, |ui| {
        ui.click("Signals").expect("the Signals heading");
    });
    interact(&mut app, |ui| {
        ui.click("Quarantined").expect("Quarantined");
    });
    assert_eq!(
        members(&app).filters.signals,
        [backcord_core::chat::MemberSignal::Quarantined]
    );
    assert!(shows(&app, "Timed Out"));
    escape(&mut app);
    assert!(!shows(&app, "Timed Out"));
    interact(&mut app, |ui| {
        ui.click("Clear").expect("Clear");
    });
    assert!(!members(&app).filters.any());

    // Roles' has a search of its own.
    interact(&mut app, |ui| {
        ui.click("Roles").expect("the Roles heading");
    });
    let _ = app.update(Message::ServerSettings(Settings::Filter("help".into())));
    assert!(shows(&app, "Helpers") && !shows(&app, "Mods"));
    escape(&mut app);

    // Invites: by inviter, counting down, and Security Actions.
    interact(&mut app, |ui| {
        ui.click("Invites").expect("Invites");
    });
    let invite = |code: &str, inviter: &str, max_uses, expires| ServerInvite {
        code: code.into(),
        inviter: Some(RoleMember {
            id: "2".into(),
            name: inviter.to_uppercase(),
            username: Some(inviter.into()),
            avatar: String::new(),
        }),
        channel: "#general".into(),
        uses: 3,
        max_uses,
        expires,
        roles: vec!["20".into()],
        bypass: max_uses == 0,
    };
    load(
        &mut app,
        SettingsSection::Invites,
        ServerSettingsPage::Invites {
            invites: vec![
                invite("zzz", "carol", 10, Some(now / 1000 + 90_000)),
                invite("bob1", "bob", 0, None),
            ],
            settings: GuildSettings::default(),
        },
    );
    for words in [
        "Active invite links",
        "Invite Code",
        "Pause Invites",
        "Create Invite Link",
        "bob",
        "carol",
        "3/10",
        "∞",
        "Bypass Join Applications",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let mut countdown = None;
    interact(&mut app, |ui| countdown = super::starting(ui, "01:0"));
    assert!(countdown.is_some(), "a day and an hour left");
    interact(&mut app, |ui| {
        ui.click("Pause Invites").expect("Pause Invites");
    });
    assert!(shows(&app, "Security Actions") && shows(&app, "2 hours"));
    let draft = |app: &App| match page(app) {
        SettingsPage::Invites(page) => page.security.clone(),
        _ => panic!("not Invites"),
    };
    assert!(draft(&app).is_some_and(|draft| !draft.changed()));
    let _ = app.update(Message::ServerSettings(Settings::Invite(
        InviteInput::PauseInvites,
    )));
    assert!(draft(&app).is_some_and(|draft| draft.invites && draft.changed()));
    escape(&mut app);
    assert!(draft(&app).is_none() && !shows(&app, "Security Actions"));
}

#[test]
fn applications_open_beside_who_applied_and_say_what_was_decided() {
    use backcord_core::{
        application::ApplicationInput,
        chat::{ApplicationStatus, JoinRequest},
    };

    use crate::server_settings::Event as Settings;
    let (mut app, _folder) = discord_server(
        permission::KICK_MEMBERS | permission::MANAGE_GUILD,
        |_, _| {},
    );
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Member Applications")
            .expect("Member Applications");
    });
    let frank = JoinRequest {
        id: "70".into(),
        user_id: "1400000000000000006".into(),
        user: "Free Nitro".into(),
        username: "frank".into(),
        created_ms: 1_790_000_000_000,
        answers: vec![("Why do you want to join?".into(), "To meet people".into())],
        ..Default::default()
    };
    load(
        &mut app,
        SettingsSection::Applications,
        ServerSettingsPage::Applications {
            requests: vec![frank.clone()],
            total: 1,
        },
    );
    for words in ["Pending (1)", "Rejected", "Approved", "Applied", "frank"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "To meet people"), "closed");

    // A row opens to the answers, the account, and what may be decided.
    interact(&mut app, |ui| {
        ui.click("Free Nitro").expect("Frank's row");
    });
    for words in ["To meet people", "Approve", "Reject", "Application Date"] {
        assert!(shows(&app, words), "{words}");
    }

    // A rejected one says by whom and why.
    let _ = app.update(Message::ServerSettings(Settings::Application(
        ApplicationInput::Tab(ApplicationStatus::Rejected),
    )));
    app.client.apply(Event::ApplicationsLoaded {
        server: SERVER.into(),
        status: ApplicationStatus::Rejected,
        result: Ok((
            vec![JoinRequest {
                reviewed_ms: 1_790_000_100_000,
                reviewed_by: Some("Alice".into()),
                rejection_reason: Some("Spam".into()),
                ..frank
            }],
            1,
        )),
    });
    let _ = app.sync();
    assert!(shows(&app, "Reviewed"));
    interact(&mut app, |ui| {
        ui.click("Free Nitro").expect("Frank's row");
    });
    assert!(shows(&app, "Reason: Spam") && !shows(&app, "Approve"));

    // None on a tab.
    app.client.apply(Event::ApplicationsLoaded {
        server: SERVER.into(),
        status: ApplicationStatus::Rejected,
        result: Ok((vec![], 0)),
    });
    let _ = app.sync();
    assert!(shows(&app, "There are no rejected applications."));
}

#[test]
fn community_and_template_pages_show_as_discords_do() {
    use backcord_core::{
        application::{CommunityInput, CommunityPage},
        chat::GuildSettings,
    };
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    open_settings(&mut app);
    for page in ["Enable Community", "Server Template"] {
        assert!(shows(&app, page), "{page}");
    }
    assert!(!shows(&app, "Onboarding"), "not before Community");

    // Enable Community: its intro, then its first step over it, whose Next
    // waits for both boxes.
    interact(&mut app, |ui| {
        ui.click("Enable Community").expect("Enable Community");
    });
    load(
        &mut app,
        SettingsSection::Community,
        ServerSettingsPage::Guild(GuildSettings::default()),
    );
    for words in [
        "Are you building a Community?",
        "Grow your community",
        "Keep members engaged",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // Its button reads as the page's row in the column does.
    let _ = app.update(Message::ServerSettings(
        crate::server_settings::Event::Community(CommunityInput::EnableOpen),
    ));
    assert!(shows(&app, "1. Safety Check"), "the steps");
    assert!(shows(&app, "Keep your community safe"));
    let form = |app: &App| match page(app) {
        SettingsPage::Community(page) => page.enable.clone().expect("the form"),
        _ => panic!("not Community"),
    };
    let original = |app: &App| match page(app) {
        SettingsPage::Community(page) => CommunityPage::clone(page).original,
        _ => panic!("not Community"),
    };
    assert!(!form(&app).may_go_on(&original(&app)));
    interact(&mut app, |ui| {
        ui.click("Verified email required").expect("the first box");
        ui.click("Scan media content from all members")
            .expect("the second box");
    });
    assert!(form(&app).may_go_on(&original(&app)));
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    assert!(shows(&app, "Set up the basics"));
    escape(&mut app);
    assert!(!shows(&app, "Set up the basics"), "Escape closes the form");

    // Server Template: what it copies, and Generate Template.
    interact(&mut app, |ui| {
        ui.click("Server Template").expect("Server Template");
    });
    load(
        &mut app,
        SettingsSection::Template,
        ServerSettingsPage::Templates(vec![]),
    );
    for words in [
        "Templates will copy:",
        "Roles and permissions",
        "Templates will not copy:",
        "Generate Template",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

#[test]
fn the_welcome_screen_and_onboarding_preview_what_members_get() {
    use backcord_core::{
        application::{CommunityInput, OnboardingPage, WelcomePage},
        chat::{OnboardingSetup, WelcomeChannel, WelcomeScreen},
    };

    use crate::server_settings::Event as Settings;
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
        server.community = true;
    });
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1400.0);
    open_settings(&mut app);

    // The Welcome Screen: a channel's emoji from the picker, and Preview.
    interact(&mut app, |ui| {
        ui.click("Welcome Screen").expect("Welcome Screen");
    });
    load(
        &mut app,
        SettingsSection::WelcomeScreen,
        ServerSettingsPage::WelcomeScreen(WelcomeScreen {
            enabled: true,
            channels: vec![WelcomeChannel {
                channel: "11".into(),
                description: "Say hello".into(),
                ..WelcomeChannel::default()
            }],
            ..WelcomeScreen::default()
        }),
    );
    for words in [
        "Your Welcome Screen is up and running.",
        "Welcome to Test",
        "Top things to do",
        "Say hello",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let welcome = |app: &App| match page(app) {
        SettingsPage::WelcomeScreen(page) => WelcomePage::clone(page),
        _ => panic!("not the Welcome Screen"),
    };
    let _ = app.update(crate::server_settings::trait_emoji(0, "🎉".into()));
    assert_eq!(
        welcome(&app).draft.channels[0].emoji_name.as_deref(),
        Some("🎉")
    );
    interact(&mut app, |ui| {
        ui.click("Preview").expect("Preview");
    });
    assert!(shows(&app, "First things to do in the server"));
    escape(&mut app);
    assert!(!present(&app, "First things to do in the server"));
    assert!(app.client.state().server_settings.is_some(), "still open");
    let _ = app.update(Message::ServerSettings(Settings::Undo));

    // Onboarding, never set up: what it is, then its parts one by one.
    interact(&mut app, |ui| {
        ui.click("Onboarding").expect("Onboarding");
    });
    load(
        &mut app,
        SettingsSection::Onboarding,
        ServerSettingsPage::Onboarding(OnboardingSetup::default()),
    );
    assert!(shows(&app, "Welcome new members with Onboarding"));
    interact(&mut app, |ui| {
        ui.click("Get Started").expect("Get Started");
    });
    let empty = "Add some channels that all users will see!";
    assert!(shows(&app, "1. Default Channels") && shows(&app, empty));
    let _ = app.update(Message::ServerSettings(Settings::Community(
        CommunityInput::DefaultChannel("11".into()),
    )));
    assert!(!present(&app, empty), "the channel's in the list");
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    assert!(shows(&app, "Pre-join Questions") && shows(&app, "Post-join Questions"));
    assert!(super::tabs_to(&app, "Add a Question"));
    interact(&mut app, |ui| {
        ui.click("Add a Question").expect("Add a Question");
    });
    let example = "What off-topic channels do you want?";
    interact(&mut app, |ui| {
        ui.click(example).expect("an example");
    });
    interact(&mut app, |ui| {
        ui.click("Add an answer").expect("Add an answer");
    });
    assert!(shows(&app, "Done"), "the new answer opens");
    let onboarding = |app: &App| match page(app) {
        SettingsPage::Onboarding(page) => OnboardingPage::clone(page),
        _ => panic!("not Onboarding"),
    };
    let prompt = &onboarding(&app).draft.prompts[0];
    assert!(prompt.in_onboarding && prompt.title == example);
    assert_eq!(prompt.options.len(), 1);
    // The overview has the switch, and previews the question.
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    assert!(shows(&app, "Onboarding is Disabled"));
    assert!(shows(&app, "You have 1 Default Channel"));
    interact(&mut app, |ui| {
        ui.click("Preview").expect("Preview");
    });
    assert!(shows(&app, "Question 1 of 1") && shows(&app, example));
}

#[test]
fn app_directory_opens_from_the_settings_column() {
    use backcord_core::application::DmScreen;
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    open_settings(&mut app);
    // The DM home's own row, under the settings, reads the same: the
    // column's comes last.
    interact(&mut app, |ui| {
        let mut row = None;
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text {
                content: "App Directory",
                visible_bounds: Some(bounds),
                ..
            } = candidate
            {
                row = Some(bounds.center());
            }
            None::<()>
        });
        ui.point_at(row.expect("App Directory"));
        let _ = ui.simulate(iced_test::simulator::click());
    });
    let state = app.client.state();
    assert!(state.server_settings.is_none(), "the settings closed");
    assert_eq!(state.dm_screen, Some(DmScreen::Apps));
}

#[test]
fn delete_server_ends_the_owners_sidebar_and_asks_for_the_name() {
    use backcord_core::application::Ownership;
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    // Tall enough for every page the owner has above it, Integrations,
    // Moderator Board and Server Backup too; a shorter window scrolls them.
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1400.0);
    open_settings(&mut app);
    assert!(shows(&app, "Delete Server"));
    interact(&mut app, |ui| {
        ui.click("Delete Server").expect("Delete Server");
    });
    let asked = |app: &App| {
        app.client
            .state()
            .server_settings
            .as_ref()
            .and_then(|settings| settings.ownership.clone())
    };
    match asked(&app) {
        Some(Ownership::Delete(ask)) => assert!(ask.by_name, "without 2FA"),
        other => panic!("not Delete Server: {other:?}"),
    }
    for words in ["Delete 'Test'", "Enter server name"] {
        assert!(shows(&app, words), "{words}");
    }
    // A wrong name, and Enter.
    interact(&mut app, |ui| {
        ui.click(Id::new("delete-server-name"))
            .expect("the name's field");
        ui.typewrite("nope");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(shows(&app, "You didn't enter the server name correctly"));
    escape(&mut app);
    assert!(asked(&app).is_none());
    assert!(app.client.state().server_settings.is_some(), "still open");
}

#[test]
fn emoji_and_stickers_show_as_discords_pages_do() {
    use backcord_core::{
        application::EmojiInput,
        chat::{GuildSettings, RoleMember, ServerEmoji, ServerSticker, StickerForm},
    };

    use crate::server_settings::Event as Settings;
    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    open_settings(&mut app);
    for page in ["Expression", "Emoji", "Stickers"] {
        assert!(shows(&app, page), "{page}");
    }
    let person = |id: &str| RoleMember {
        id: id.into(),
        name: format!("user{id}"),
        username: None,
        avatar: String::new(),
    };
    let emojis = |app: &App| match page(app) {
        SettingsPage::Emoji(page) => page
            .emojis
            .iter()
            .map(|emoji| emoji.name.clone())
            .collect::<Vec<_>>(),
        _ => panic!("not Emoji"),
    };

    // Emoji: newest first; only her own may change.
    interact(&mut app, |ui| {
        ui.click("Emoji").expect("Emoji");
    });
    let emoji = |id: &str, by: &str| ServerEmoji {
        id: id.into(),
        name: format!("emoji{id}"),
        animated: false,
        available: true,
        user: Some(person(by)),
        picture: format!("https://cdn/emojis/{id}.png"),
    };
    load(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("5", "2"), emoji("6", "1")],
            settings: GuildSettings::default(),
        },
    );
    for words in [
        "Upload Emoji",
        "48 slots available",
        "Uploaded By",
        "emoji5",
        "user2",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // The table with none in it stays, past the window's foot.
    for words in ["Animated Emoji", "50 slots available", "None"] {
        assert!(present(&app, words), "{words}");
    }
    let field = |id: &str| Id::from(format!("emoji-name-{id}"));
    let mut fields = (false, false);
    interact(&mut app, |ui| {
        fields = (ui.find(field("6")).is_ok(), ui.find(field("5")).is_ok());
    });
    assert_eq!(fields, (true, false), "only her own is a field");
    // Renamed in place, on Enter.
    interact(&mut app, |ui| {
        ui.click(field("6")).expect("emoji6's field");
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.typewrite("x");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert_eq!(emojis(&app), ["emoji5", "emoji6x"]);
    let _ = app.update(Message::ServerSettings(Settings::Emoji(
        EmojiInput::Delete("6".into()),
    )));
    assert_eq!(emojis(&app), ["emoji5"]);
    // Undo puts it back while its bar shows.
    interact(&mut app, |ui| {
        ui.click("Undo").expect("Undo");
    });
    assert_eq!(emojis(&app), ["emoji5", "emoji6x"]);
    assert!(!shows(&app, "Undo"));

    // Stickers: Discord's cards, and the form.
    interact(&mut app, |ui| {
        ui.click("Stickers").expect("Stickers");
    });
    let sticker = |id: &str| ServerSticker {
        id: id.into(),
        form: StickerForm {
            name: format!("sticker{id}"),
            tags: "👋".into(),
            description: String::new(),
        },
        format: 1,
        available: true,
        user_id: Some("1".into()),
        user: Some(person("1")),
        picture: Some(format!("https://cdn/stickers/{id}.png")),
    };
    load(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("7"), sticker("8"), sticker("9")],
            settings: GuildSettings::default(),
        },
    );
    for words in [
        "Free Slots",
        "2 of 5 slots available",
        "Level 1",
        "2 Boosts",
        "sticker7",
        "sticker9",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Upload Sticker").expect("Upload Sticker");
    });
    interact(&mut app, |ui| {
        ui.click(Id::new("sticker-name")).expect("the name's field");
        ui.typewrite("wave");
    });
    // The related emoji comes from the emoji picker: a custom one by its id.
    interact(&mut app, |ui| {
        ui.click("Click to Select").expect("related emoji");
    });
    let target = app.win.picker.get().map(|picker| picker.target.clone());
    assert!(matches!(target, Some(crate::picker::Target::Expression(_))));
    escape(&mut app);
    assert!(app.win.picker.get().is_none(), "the picker closes first");
    let pick = |app: &mut App, key: &str| {
        let _ = crate::picker::place_emoji(
            app,
            crate::picker::Target::Expression(Point::ORIGIN),
            key.into(),
            false,
        );
    };
    pick(&mut app, "party:300");
    let tags = |app: &App| match page(app) {
        SettingsPage::Stickers(page) => page.draft.as_ref().expect("the form").form.tags.clone(),
        _ => panic!("not Stickers"),
    };
    assert_eq!(tags(&app), "300");
    pick(&mut app, "👋");
    assert_eq!(tags(&app), "👋");
    assert!(shows(&app, ":wave:"));
    let draft = |app: &App| match page(app) {
        SettingsPage::Stickers(page) => page.draft.clone(),
        _ => panic!("not Stickers"),
    };
    let form = draft(&app).expect("the form");
    assert!(form.editing.is_none() && !form.ready(), "no file yet");
    assert_eq!(form.form.name, "wave");
    assert!(shows(
        &app,
        "File should be APNG, JPG, PNG or GIF (512 KB max)"
    ));
    interact(&mut app, |ui| {
        ui.click("Never Mind").expect("Never Mind");
    });
    assert!(draft(&app).is_none());
}

#[test]
fn soundboard_lists_its_slots_and_who_added_each_sound() {
    use backcord_core::{
        application::SoundInput,
        chat::{RoleMember, ServerSound},
    };

    use crate::server_settings::Event as Settings;
    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Soundboard").expect("Soundboard");
    });
    load(
        &mut app,
        SettingsSection::Soundboard,
        ServerSettingsPage::Soundboard(Vec::new()),
    );
    assert!(shows(&app, "No Sounds") && shows(&app, "Upload Sound"));
    let sound = |id: &str, emoji: &str, emoji_id: Option<&str>| ServerSound {
        id: id.into(),
        name: format!("sound{id}"),
        volume: 100,
        emoji: Some(emoji.into()),
        emoji_id: emoji_id.map(str::to_owned),
        user_id: Some("1".into()),
        user: Some(RoleMember {
            id: "1".into(),
            name: "Alice".into(),
            username: None,
            avatar: String::new(),
        }),
    };
    app.client.apply(Event::SoundsLoaded {
        server: SERVER.into(),
        result: Ok(vec![
            sound("7", "🔔", None),
            sound("8", "talk", Some("300")),
        ]),
    });
    let _ = app.sync();
    for words in ["6 Slots of 8 available", "Uploaded By", "sound7", "Alice"] {
        assert!(shows(&app, words), "{words}");
    }
    // A custom emoji is its picture, here and in the form, not its name.
    assert!(!shows(&app, ":talk:") && !shows(&app, "talk"));
    let _ = app.update(Message::ServerSettings(Settings::Sound(SoundInput::Edit(
        "8".into(),
    ))));
    assert!(shows(&app, "Edit Sound") && !shows(&app, "talk"));
    let SettingsPage::Soundboard(page) = page(&app) else {
        panic!("not Soundboard");
    };
    let form = page.form.as_ref().expect("the form");
    assert_eq!(form.emoji_id.as_deref(), Some("300"));
    // A click on who added it opens their profile.
    let _ = app.update(Message::ServerSettings(Settings::Sound(SoundInput::Close)));
    interact(&mut app, |ui| {
        ui.click("Alice").expect("Alice");
    });
    assert!(app.client.state().profile.is_some());
}

#[test]
fn an_emoji_name_being_written_goes_as_the_page_changes() {
    use backcord_core::chat::{
        Command, DiscordCommand, EmojiAction, GuildSettings, RoleMember, ServerEmoji,
    };
    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Emoji").expect("Emoji");
    });
    load(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![ServerEmoji {
                id: "6".into(),
                name: "emoji6".into(),
                animated: false,
                available: true,
                user: Some(RoleMember {
                    id: "1".into(),
                    name: "user1".into(),
                    username: None,
                    avatar: String::new(),
                }),
                picture: "https://cdn/emojis/6.png".into(),
            }],
            settings: GuildSettings::default(),
        },
    );
    interact(&mut app, |ui| {
        ui.click(Id::from("emoji-name-6".to_owned()))
            .expect("emoji6's field");
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.typewrite("x");
    });
    let _ = std::mem::take(&mut app.client.sent);
    interact(&mut app, |ui| {
        ui.click("Stickers").expect("Stickers");
    });
    let renamed = app.client.sent.iter().any(|command| {
        matches!(
            command,
            Command::Discord(DiscordCommand::Emoji {
                action: EmojiAction::Rename { id, name },
                ..
            }) if id == "6" && name == "emoji6x"
        )
    });
    assert!(renamed, "the name typed goes with the page left");
}

#[test]
fn a_name_begun_in_another_emojis_row_sends_only_the_row_left() {
    use backcord_core::chat::{
        Command, DiscordCommand, EmojiAction, GuildSettings, RoleMember, ServerEmoji,
    };
    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Emoji").expect("Emoji");
    });
    let emoji = |id: &str| ServerEmoji {
        id: id.into(),
        name: format!("emoji{id}"),
        animated: false,
        available: true,
        user: Some(RoleMember {
            id: "1".into(),
            name: "user1".into(),
            username: None,
            avatar: String::new(),
        }),
        picture: format!("https://cdn/emojis/{id}.png"),
    };
    load(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("6"), emoji("7")],
            settings: GuildSettings::default(),
        },
    );
    for id in ["6", "7"] {
        interact(&mut app, |ui| {
            ui.click(Id::from(format!("emoji-name-{id}")))
                .expect("the emoji's field");
            ui.tap_key(keyboard::Key::Named(key::Named::End));
            ui.typewrite("x");
        });
    }
    let renamed: Vec<(&str, &str)> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Emoji {
                action: EmojiAction::Rename { id, name },
                ..
            }) => Some((id.as_str(), name.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        renamed,
        [("6", "emoji6x")],
        "the name still being written in the second row waits"
    );
}

#[test]
fn integrations_list_followed_channels_and_apps_as_discords_do() {
    use backcord_core::{
        application::{Action, IntegrationsTab, WebhookInput},
        chat::{ServerApp, Webhook},
    };
    let (mut app, _folder) = discord_server(
        permission::MANAGE_GUILD | permission::MANAGE_WEBHOOKS,
        |_, _| {},
    );
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2000.0);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Integrations").expect("Integrations");
    });
    load(
        &mut app,
        SettingsSection::Webhooks,
        ServerSettingsPage::Webhooks(vec![
            Webhook {
                id: "40".into(),
                name: "Captain Hook".into(),
                channel: "11".into(),
                kind: 1,
                ..Default::default()
            },
            Webhook {
                id: "41".into(),
                name: "News #announcements".into(),
                channel: "11".into(),
                kind: 2,
                source_guild: Some("News".into()),
                source_channel: Some("announcements".into()),
                ..Default::default()
            },
        ]),
    );
    // The first page counts each part; Bots and Apps waits for Discord's
    // list. Webhooks leaves the followed channel's to Channels Followed.
    let back = |app: &mut App| {
        app.client
            .dispatch(Action::Webhooks(WebhookInput::Tab(IntegrationsTab::Apps)));
        let _ = app.sync();
    };
    assert!(shows(&app, "1 webhook") && shows(&app, "1 channel"));
    assert!(!shows(&app, "Bots and Apps") && !shows(&app, "Captain Hook"));
    interact(&mut app, |ui| {
        ui.click("Webhooks").expect("Webhooks");
    });
    assert!(shows(&app, "Captain Hook") && !shows(&app, "News #announcements"));
    back(&mut app);
    interact(&mut app, |ui| {
        ui.click("Channels Followed").expect("Channels Followed");
    });
    assert!(shows(&app, "News #announcements") && shows(&app, "#announcements from News"));
    interact(&mut app, |ui| {
        ui.click("News #announcements")
            .expect("the followed channel");
    });
    assert!(shows(&app, "Announcement Name") && shows(&app, "Post To"));
    interact(&mut app, |ui| {
        ui.click("Unfollow").expect("Unfollow");
    });
    assert!(shows(&app, "Unfollow News #announcements"));
    escape(&mut app);
    assert!(!shows(&app, "Unfollow News #announcements"));

    app.client.apply(Event::ServerAppsLoaded {
        server: SERVER.into(),
        result: Ok(vec![ServerApp {
            id: "50".into(),
            name: "Status Bot".into(),
            added_by: Some("Bob".into()),
            added_ms: 1_767_268_800_000,
            permissions: Some(permission::SEND_MESSAGES),
            scopes: vec!["bot".into()],
            ..Default::default()
        }]),
    });
    back(&mut app);
    assert!(shows(&app, "Bots and Apps") && shows(&app, "Added on Jan 1, 2026 by Bob"));
    interact(&mut app, |ui| {
        ui.click("Status Bot").expect("Status Bot");
    });
    // Its own page, with all its bot may and may not do and Remove App.
    assert!(!shows(&app, "Bots and Apps"));
    assert!(shows(&app, "Granted permissions") && shows(&app, "Send Messages and Create Posts"));
    assert!(shows(&app, "Denied permissions") && shows(&app, "Administrator"));
    interact(&mut app, |ui| {
        ui.click("Remove App").expect("Remove App");
    });
    assert!(shows(&app, "Remove Status Bot"));
}

#[test]
fn emoji_studio_frames_the_picture_before_it_uploads() {
    use backcord_core::{
        application::{Action, EmojiInput},
        chat::{GuildSettings, PickedPicture, ServerPicture},
        emoji_studio::EmojiSource,
    };

    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Emoji").expect("Emoji");
    });
    load(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![],
            settings: GuildSettings::default(),
        },
    );
    let path = std::path::PathBuf::from("/tmp/banner.png");
    app.client.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Emoji,
        path: path.clone(),
    });
    // A wide picture: Emoji Studio can zoom out to all of it.
    let work = image::RgbaImage::from_fn(200, 100, |x, _| {
        if x < 100 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 255, 255])
        }
    });
    app.client.apply(Event::ServerPicture {
        kind: ServerPicture::Emoji,
        path,
        result: Ok(PickedPicture {
            mime: "image/png",
            data: Arc::from(&b"png"[..]),
            preview: Arc::default(),
            studio: Some(Arc::new(EmojiSource::new(work, None))),
        }),
    });
    let _ = app.sync();
    for words in ["Add Emoji", "Zoom", "Preview", "Emoji name", "Finish"] {
        assert!(shows(&app, words), "{words}");
    }
    let framing = |app: &App| match page(app) {
        SettingsPage::Emoji(page) => page.upload.as_ref().expect("the dialog").framing,
        _ => panic!("not Emoji"),
    };
    let press = |app: &mut App, input: EmojiInput| {
        let _ = app.update(Message::ServerSettings(
            crate::server_settings::Event::Emoji(input),
        ));
    };
    press(&mut app, EmojiInput::Rotate);
    assert_eq!(framing(&app).turns, 1);
    press(&mut app, EmojiInput::Flip);
    assert!(framing(&app).flip);
    press(&mut app, EmojiInput::ZoomBy(250));
    assert_eq!(framing(&app).zoom, 1.25);
    press(&mut app, EmojiInput::Reset);
    assert_eq!((framing(&app).zoom, framing(&app).flip), (1.0, false));
    let _ = app.update(Message::ServerSettings(
        crate::server_settings::Event::Emoji(EmojiInput::Pan(100, 0)),
    ));
}

#[test]
fn command_permissions_open_from_an_app_and_list_who_may_use_its_commands() {
    use backcord_core::chat::{AppCommand, AppCommands, CommandOverwrite, ServerApp};
    let (mut app, _folder) = discord_server(
        permission::MANAGE_GUILD | permission::MANAGE_WEBHOOKS | permission::MANAGE_ROLES,
        |_, _| {},
    );
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Integrations").expect("Integrations");
    });
    load(
        &mut app,
        SettingsSection::Webhooks,
        ServerSettingsPage::Webhooks(vec![]),
    );
    app.client.apply(Event::ServerAppsLoaded {
        server: SERVER.into(),
        result: Ok(vec![ServerApp {
            id: "50".into(),
            application: "7".into(),
            name: "Status Bot".into(),
            permissions: Some(0),
            ..Default::default()
        }]),
    });
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Status Bot").expect("Status Bot");
    });
    assert!(shows(&app, "Command Permissions"), "an app opens to them");
    app.client.apply(Event::AppCommandsLoaded {
        server: SERVER.into(),
        app: "7".into(),
        result: Ok(AppCommands {
            commands: vec![
                AppCommand {
                    id: "70".into(),
                    name: "ping".into(),
                    ..Default::default()
                },
                AppCommand {
                    id: "71".into(),
                    name: "echo".into(),
                    ..Default::default()
                },
            ],
            overwrites: vec![(
                "70".into(),
                vec![CommandOverwrite {
                    id: "30".into(),
                    kind: 1,
                    allowed: false,
                }],
            )],
            roles: vec![("30".into(), "Moderators".into(), 1)],
            members: vec![],
        }),
    });
    let _ = app.sync();
    assert!(shows(&app, "ping") && shows(&app, "echo"));
    assert!(shows(&app, "Has Overrides"), "ping has one");
    interact(&mut app, |ui| {
        ui.click("ping").expect("ping");
    });
    assert!(shows(&app, "Modify Command Permissions"));
    assert!(shows(&app, "Moderators"), "the role it denies");
    assert!(shows(&app, "This command has no channel overrides"));
    interact(&mut app, |ui| {
        ui.click("Add Channels").expect("Add Channels");
    });
    assert!(shows(&app, "All Channels"));
    escape(&mut app);
    assert!(!shows(&app, "All Channels") && shows(&app, "Modify Command Permissions"));
    escape(&mut app);
    assert!(!shows(&app, "Modify Command Permissions"));
}

#[test]
fn access_shows_how_people_join_and_writes_the_rules_in_a_narrow_window() {
    use backcord_core::chat::{AccessSettings, JoinWay};
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.shell.frame = iced::Size::new(620.0, 1600.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Access").expect("Access");
    });
    load(
        &mut app,
        SettingsSection::Access,
        ServerSettingsPage::Access(AccessSettings {
            way: JoinWay::Apply,
            questions: 2,
            ..Default::default()
        }),
    );
    for words in ["Apply to Join", "Server Rules", "Age-Restricted Server"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Add a Rule"), "while they're off");
    interact(&mut app, |ui| {
        ui.click("Server Rules").expect("Server Rules");
    });
    assert!(shows(&app, "Add a Rule") && shows(&app, "1 of 16 rules"));
    assert!(shows(&app, "Examples to start from"));
    let SettingsPage::Access(access) = page(&app) else {
        panic!("Access");
    };
    assert_eq!(access.draft.rules, [""]);
}

#[test]
fn official_messages_page_lists_for_a_verified_server_and_previews_its_colour() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |server, _| {
        server.verified = true;
    });
    app.shell.frame = iced::Size::new(app.shell.frame.width, 1200.0);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Official Messages").expect("Official Messages");
    });
    load(
        &mut app,
        SettingsSection::Official,
        ServerSettingsPage::Guild(Default::default()),
    );
    for words in [
        "Set the highlight and text color used for official messages made by user roles that have the qualifying permission.",
        "Highlight color",
        "Preview",
        "rocks are really old",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

/// Server Insights, for one who may only view them: its tabs, a chart's
/// figure and bars, and a table whose channel has a long name with no
/// spaces, all inside a narrow window, with Italian words as long as
/// Discord's own.
#[test]
fn server_insights_stay_inside_a_narrow_window() {
    use backcord_core::chat::{
        Insights, InsightsChart, InsightsFigure, InsightsTab, InsightsTable,
    };
    const CHANNEL: &str =
        "canale-generale-dei-membri-più-attivi-della-comunità_senza_spazi_1234567890";
    const TITLE: &str = "Membri che hanno parlato almeno una volta nei canali vocali durante le ultime quattro settimane";
    let (mut app, _folder) = discord_server(permission::VIEW_GUILD_ANALYTICS, |_, _| {});
    app.shell.frame = iced::Size::new(520.0, 900.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    let days = |values: &[f64]| {
        values
            .iter()
            .enumerate()
            .map(|(at, value)| (format!("2026-12-{:02}", at + 1), *value))
            .collect()
    };
    load(
        &mut app,
        SettingsSection::Insights,
        ServerSettingsPage::Insights(Box::new(Insights {
            tab: InsightsTab::Overview,
            charts: vec![
                InsightsChart {
                    title: TITLE,
                    percent: false,
                    figure: InsightsFigure::Total,
                    days: days(&[3.0, 0.0, 12.0, 1234567.0]),
                },
                InsightsChart {
                    title: "Visitors who talked",
                    percent: true,
                    figure: InsightsFigure::Mean,
                    days: days(&[12.5, 40.0]),
                },
            ],
            tables: vec![InsightsTable {
                title: TITLE,
                columns: vec!["Channel", "Messages", "Most who talked in a day"],
                rows: vec![(CHANNEL.into(), vec![123456789.0, 42.0])],
            }],
        })),
    );
    assert!(super::present(&app, "1234582"), "the total over the chart");
    let window = app.ctx().look.window;
    let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), window, app.view());
    assert!(ui.find(CHANNEL).is_ok(), "the channel shows");
    let spilt: Vec<String> = super::shop::spilling(&mut ui, iced::Rectangle::with_size(window))
        .into_iter()
        .filter(|found| {
            [
                CHANNEL,
                TITLE,
                "Overview",
                "Growth",
                "Engagement",
                "Audience",
                "Server Insights",
                "123456789",
                "Most who talked",
            ]
            .iter()
            .any(|words| found.contains(words))
        })
        .collect();
    assert!(spilt.is_empty(), "{spilt:#?}");
}

/// Server Profile's traits: a slot's button opens the emoji picker, whose
/// emoji it takes, Escape closes the picker alone, and the X clears both.
#[test]
fn a_traits_emoji_is_picked_in_its_field_and_cleared_with_its_words() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2400.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    load(
        &mut app,
        SettingsSection::Profile,
        ServerSettingsPage::Profile(ServerProfile {
            name: "Test".into(),
            traits: vec![backcord_core::chat::ServerTrait {
                label: "Chill".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
    );
    let first = |app: &App| match page(app) {
        SettingsPage::Profile(page) => page.traits[0].clone(),
        _ => panic!("not Server Profile"),
    };
    interact(&mut app, |ui| {
        ui.click(Id::new("server-trait-emoji-0"))
            .expect("its button");
    });
    let target = app.win.picker.get().map(|picker| picker.target.clone());
    assert!(matches!(
        target,
        Some(crate::picker::Target::ServerTrait(0, _))
    ));
    escape(&mut app);
    assert!(!app.win.picker.is_open());
    assert!(app.client.state().server_settings.is_some());

    let _ = crate::picker::place_emoji(
        &mut app,
        crate::picker::Target::ServerTrait(0, Point::ORIGIN),
        "🐧".into(),
        false,
    );
    assert_eq!(first(&app).emoji.as_deref(), Some("penguin"));
    assert!(shows(&app, "Save Changes"));
    interact(&mut app, |ui| {
        ui.click(Id::new("server-trait-clear-0")).expect("its X");
    });
    assert_eq!(first(&app), Default::default());
}

/// Engagement's widget, once on, gives the server's id, its JSON address
/// and the HTML to copy, and a copied one says so.
#[test]
fn the_server_widget_shows_what_to_copy_once_on() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.shell.frame = iced::Size::new(app.shell.frame.width, 3000.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Engagement").expect("Engagement");
    });
    load(
        &mut app,
        SettingsSection::Engagement,
        ServerSettingsPage::Guild(backcord_core::chat::GuildSettings {
            widget: Some(backcord_core::chat::ServerWidget {
                enabled: false,
                channel: None,
            }),
            ..Default::default()
        }),
    );
    assert!(!present(&app, "JSON API"), "not while it's off");
    interact(&mut app, |ui| {
        ui.click("Enable Server Widget").expect("the switch");
    });
    assert!(present(&app, "Server ID") && present(&app, "Premade Widget"));
    assert!(present(
        &app,
        "https://discord.com/api/guilds/10/widget.json"
    ));
    assert!(!present(&app, "Copied!"));
    interact(&mut app, |ui| {
        ui.click("Copy").expect("Copy");
    });
    assert!(present(&app, "Copied!"));
}

/// A boost perk the server's level doesn't unlock leads to User Settings'
/// Server Boost, in place of the server's settings.
#[test]
fn a_locked_boost_perk_opens_server_boost() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2400.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Boost Perks").expect("Boost Perks");
    });
    load(
        &mut app,
        SettingsSection::BoostPerks,
        ServerSettingsPage::Guild(backcord_core::chat::GuildSettings {
            premium_tier: 1,
            ..Default::default()
        }),
    );
    // The invite background is unlocked at level 1; the rest isn't.
    assert!(present(&app, "Unlocked") && present(&app, "Upload Background"));
    assert!(present(&app, "Level 2") && present(&app, "Level 3"));
    interact(&mut app, |ui| {
        ui.click("Unlock with Boosting").expect("the button");
    });
    assert!(app.client.state().server_settings.is_none());
    assert_eq!(
        app.win.settings_section,
        crate::settings::Section::ServerBoost
    );
}

/// Server Tag as Discord's page has it: the packs' badges folded until
/// they're asked for, other letters warned of, and the saved tag adopted
/// from the card beside them.
#[test]
fn a_servers_tag_is_chosen_from_badges_and_adopted() {
    let (mut app, _folder) = discord_server(permission::MANAGE_GUILD, |server, _| {
        server.guild_tags = true;
    });
    app.shell.frame = iced::Size::new(1400.0, 2400.0);
    crate::window_bar::fit_window(&mut app);
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Server Tag").expect("Server Tag");
    });
    load(
        &mut app,
        SettingsSection::ServerTag,
        ServerSettingsPage::Tag(backcord_core::chat::TagSettings {
            tag: Some("CREW".into()),
            badge: 6,
            ..Default::default()
        }),
    );
    for words in [
        "Choose Name",
        "Choose Badge",
        "Choose Color",
        "check out my tag!",
    ] {
        assert!(present(&app, words), "{words}");
    }
    let warned = "Updating your Server Tag will require all of your members to manually reapply the tag to their profile. We do this to prevent abuse.";
    assert!(!present(&app, warned));
    assert!(!present(&app, "Unlock with Boosting"));
    interact(&mut app, |ui| {
        ui.click("Show all badges").expect("the locked badges");
    });
    assert!(present(&app, "Unlock with Boosting") && present(&app, "Hide locked badges"));

    interact(&mut app, |ui| {
        ui.click(Id::new("server-tag-name"))
            .expect("the name's field");
        ui.tap_key(keyboard::Key::Named(key::Named::Backspace));
    });
    assert!(present(&app, warned));
    assert!(shows(&app, "Save Changes"));

    interact(&mut app, |ui| {
        ui.click("Adopt Tag").expect("Adopt Tag");
    });
    let SettingsPage::ServerTag(page) = page(&app) else {
        panic!("not Server Tag");
    };
    assert!(page.adopting);
}

/// A picture or sound chosen goes to the server, role or webhook its file
/// dialog was opened for, not to another opened since.
#[test]
fn a_file_chosen_goes_only_to_the_role_webhook_or_server_that_asked() {
    use crate::server_settings::Event as Settings;
    use backcord_core::{
        application::{Action, SoundInput, WebhookInput},
        chat::{ServerPicture, Webhook},
    };
    // Her own server, whose boosts give roles icons.
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.owner_id = Some("1".into());
    });
    app.shell.frame = iced::Size::new(app.shell.frame.width, 2000.0);
    let role = |id: &str, name: &str, position: i64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    let reading = |app: &App| {
        let settings = app.client.state().server_settings.as_ref();
        settings.expect("the settings").reading.is_some()
    };
    let picked = |kind, server: &str, open: &str| {
        let to = (server.to_owned(), Some(open.to_owned()));
        Message::ServerSettings(Settings::Picked(kind, to, "/tmp/a.png".into()))
    };
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![role("30", "Crew", 1), role("10", "@everyone", 0)],
            role_icons: true,
            ..Default::default()
        }),
    );
    interact(&mut app, |ui| {
        ui.click("Crew").expect("Crew's row");
    });
    let _ = app.update(picked(ServerPicture::RoleIcon, SERVER, "31"));
    assert!(!reading(&app), "chosen for another role");
    let _ = app.update(picked(ServerPicture::RoleIcon, "discord:12", "30"));
    assert!(!reading(&app), "chosen for another server's");
    let _ = app.update(picked(ServerPicture::RoleIcon, SERVER, "30"));
    assert!(reading(&app));

    let open = |app: &mut App, section, page| {
        app.client.dispatch(Action::CloseServerSettings);
        app.client
            .dispatch(Action::OpenServerSettings(SERVER.into()));
        app.client.dispatch(Action::ServerSettingsSection(section));
        load(app, section, page);
    };
    let hook = |id: &str| Webhook {
        id: id.into(),
        name: format!("Hook {id}"),
        channel: "11".into(),
        kind: 1,
        ..Default::default()
    };
    open(
        &mut app,
        SettingsSection::Webhooks,
        ServerSettingsPage::Webhooks(vec![hook("40"), hook("41")]),
    );
    app.client
        .dispatch(Action::Webhooks(WebhookInput::Open("41".into())));
    let _ = app.sync();
    let _ = app.update(picked(ServerPicture::Webhook, SERVER, "40"));
    assert!(!reading(&app), "chosen for another webhook");
    let _ = app.update(picked(ServerPicture::Webhook, SERVER, "41"));
    assert!(reading(&app));

    open(
        &mut app,
        SettingsSection::Soundboard,
        ServerSettingsPage::Soundboard(Vec::new()),
    );
    let _ = app.update(Message::ServerSettings(Settings::Sound(SoundInput::Upload)));
    let file = |app: &App| match page(app) {
        SettingsPage::Soundboard(page) => page.form.as_ref().expect("the form").file.clone(),
        _ => panic!("not Soundboard"),
    };
    let sound = |server: &str| {
        Message::ServerSettings(Settings::SoundPicked(server.into(), "/tmp/horn.ogg".into()))
    };
    let _ = app.update(sound("discord:12"));
    assert_eq!(file(&app), None, "chosen for another server");
    let _ = app.update(sound(SERVER));
    assert_eq!(file(&app).as_deref(), Some("/tmp/horn.ogg"));
}
