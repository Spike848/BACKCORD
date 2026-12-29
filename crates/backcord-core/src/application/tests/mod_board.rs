//! BACKCORD's own for a server's moderators: Moderator Board, Join Rush
//! Warning, two roles side by side and Server Backup.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::chat::{
    AuditChange, AuditEntry, AuditLog, AuditQuery, AuditUser, BackupChange, BackupChanged,
    BackupDone, BackupItem, BackupWork, JoinMethod, ListedMember, MembersQuery, RoleDetail,
    RoleMember, ServerRoles, ServerSettingsPage, SettingsSection,
};
use backcord_discord::ready::permission;

const SERVER: &str = "discord:10";
const START: u64 = 1_790_000_000_000;

fn granting(bits: u64) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_role(&json!({"id": "20", "name": "Mods", "position": 2,
                                "permissions": bits.to_string()}));
    });
    app.state.discord_online = true;
    app
}

fn open(app: &mut Application, section: SettingsSection) -> Vec<Effect> {
    app.dispatch(Action::OpenServerSettings(SERVER.into()));
    app.dispatch(Action::ServerSettingsSection(section))
}

fn board(app: &Application) -> &ModBoardPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::ModBoard(page)) => page,
        _ => panic!("Moderator Board isn't open"),
    }
}

/// The rows that show, by kind and Unix minute after the start.
fn rows(app: &Application) -> Vec<(BoardKind, u64)> {
    let minute = |seconds: u64| (seconds - START / 1000) / 60;
    board(app)
        .rows()
        .map(|row| match row {
            BoardRow::Person(kind, person) => (kind, minute(person.at)),
            BoardRow::Logged(kind, row) => (kind, minute(row.end)),
        })
        .collect()
}

fn entry(minutes: u64, action: u16, key: &str) -> AuditEntry {
    let id = ((START + minutes * 60_000 - 1_420_070_400_000) << 22).to_string();
    AuditEntry {
        id,
        action,
        target: Some("7".into()),
        user: Some("5".into()),
        changes: vec![AuditChange {
            key: key.into(),
            old: Value::Null,
            new: json!("2026-12-29T10:00:00+00:00"),
        }],
        ..Default::default()
    }
}

fn log(entries: Vec<AuditEntry>) -> AuditLog {
    let user = |name: &str| AuditUser {
        name: name.into(),
        avatar: String::new(),
    };
    AuditLog {
        entries,
        users: [("5", user("mallory")), ("7", user("bob"))]
            .into_iter()
            .map(|(id, user)| (id.to_owned(), user))
            .collect(),
        names: HashMap::default(),
    }
}

fn member(id: &str, minutes: u64) -> ListedMember {
    ListedMember {
        person: RoleMember {
            id: id.into(),
            name: format!("user{id}"),
            username: None,
            avatar: String::new(),
        },
        roles: vec![],
        joined: START + minutes * 60_000,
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

fn asked_log(effects: &[Effect]) -> AuditQuery {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::AuditLog { server, query }))] => {
            assert_eq!(server, SERVER);
            query.clone()
        }
        other => panic!("{} effects", other.len()),
    }
}

fn asked_members(effects: &[Effect]) -> MembersQuery {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Members { server, query }))] => {
            assert_eq!(server, SERVER);
            query.clone()
        }
        other => panic!("{} effects", other.len()),
    }
}

/// Answers each page of the log the board asks for, with `entries` of its
/// action; what it asked for, in order.
fn answer(
    app: &mut Application,
    mut effects: Vec<Effect>,
    entries: impl Fn(u16) -> Vec<AuditEntry>,
) -> Vec<u16> {
    let mut asked = vec![];
    while !effects.is_empty() {
        let query = asked_log(&effects);
        let action = query.action.unwrap();
        asked.push(action);
        effects = app.apply(Event::AuditLogLoaded {
            server: SERVER.into(),
            query,
            result: Ok(log(entries(action))),
        });
    }
    asked
}

/// The board of someone who may see all of it, loaded: a join, a ban, a
/// kick, a timeout beside a nickname, and AutoMod.
fn loaded() -> Application {
    let mut app = granting(permission::VIEW_AUDIT_LOG | permission::MANAGE_GUILD);
    let effects = open(&mut app, SettingsSection::ModBoard);
    let query = asked_members(&effects);
    assert_eq!((query.sort, query.limit), (1, 50), "the newest first");
    let effects = app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok((vec![member("7", 10)], Some(1))),
    });
    let asked = answer(&mut app, effects, |action| match action {
        22 => vec![entry(30, 22, "")],
        20 => vec![entry(20, 20, "")],
        24 => vec![
            entry(45, 24, "nick"),
            entry(40, 24, "communication_disabled_until"),
        ],
        143 => vec![entry(5, 143, "")],
        _ => vec![],
    });
    assert_eq!(asked, [22, 20, 24, 143, 144, 145], "one after another");
    app
}

#[test]
fn the_board_puts_joins_and_the_log_in_one_list_newest_first() {
    let mut app = loaded();
    assert!(!board(&app).loading() && !board(&app).older());
    assert_eq!(
        rows(&app),
        [
            (BoardKind::Timeout, 40),
            (BoardKind::Ban, 30),
            (BoardKind::Kick, 20),
            (BoardKind::Join, 10),
            (BoardKind::AutoMod, 5),
        ],
        "a nickname is no timeout"
    );
    app.dispatch(Action::ModBoard(BoardInput::Only(Some(BoardKind::Ban))));
    assert_eq!(rows(&app), [(BoardKind::Ban, 30)]);
}

#[test]
fn what_happens_while_the_board_is_open_goes_on_top_without_asking() {
    let mut app = loaded();
    let kick = || Event::Moderated {
        server: SERVER.into(),
        log: Box::new(log(vec![entry(50, 20, "")])),
    };
    assert!(app.apply(kick()).is_empty());
    // Told twice, it's there once.
    app.apply(kick());
    app.apply(Event::MemberJoined {
        server: SERVER.into(),
        user: "8".into(),
        name: "carol".into(),
        joined: START + 60 * 60_000,
    });
    assert_eq!(
        rows(&app)[..3],
        [
            (BoardKind::Join, 60),
            (BoardKind::Kick, 50),
            (BoardKind::Timeout, 40)
        ]
    );
    // Who left is known only as it happens.
    app.apply(Event::MemberLeft {
        server: SERVER.into(),
        user: "8".into(),
    });
    app.dispatch(Action::ModBoard(BoardInput::Only(Some(BoardKind::Leave))));
    assert_eq!(board(&app).rows().count(), 1);
}

#[test]
fn rows_older_than_what_a_kind_is_known_to_wait_for_it() {
    let mut app = granting(permission::VIEW_AUDIT_LOG);
    let effects = open(&mut app, SettingsSection::ModBoard);
    // Without a moderator's permission no members are searched. A full page
    // of bans reaches back to minute 100, and a kick is older than that.
    let asked = answer(&mut app, effects, |action| match action {
        22 => (0..AUDIT_PAGE as u64)
            .map(|at| entry(100 + 10 * (AUDIT_PAGE as u64 - 1 - at), 22, ""))
            .collect(),
        20 => vec![entry(3, 20, "")],
        _ => vec![],
    });
    assert_eq!(asked.len(), 6);
    assert!(!rows(&app).contains(&(BoardKind::Kick, 3)));
    assert!(board(&app).older());
    // Load More asks for older bans, from the oldest, and then the kick
    // shows.
    let query = asked_log(&app.dispatch(Action::ModBoard(BoardInput::More)));
    assert_eq!(query.action, Some(22));
    assert_eq!(query.before, Some(entry(100, 22, "").id));
    let effects = app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query,
        result: Ok(log(vec![])),
    });
    assert!(effects.is_empty());
    assert!(rows(&app).contains(&(BoardKind::Kick, 3)));
    assert!(!board(&app).older());
}

#[test]
fn a_refusal_stops_the_board_until_its_tried_again() {
    let mut app = granting(permission::VIEW_AUDIT_LOG);
    let effects = open(&mut app, SettingsSection::ModBoard);
    let query = asked_log(&effects);
    let effects = app.apply(Event::AuditLogLoaded {
        server: SERVER.into(),
        query: query.clone(),
        result: Err("no".into()),
    });
    assert!(effects.is_empty(), "nothing more is asked");
    assert_eq!(board(&app).error.as_deref(), Some("no"));
    let again = asked_log(&app.dispatch(Action::ModBoard(BoardInput::Retry)));
    assert_eq!(again, query);
}

/// Joins of `people` different people, all at `now`.
fn join(app: &mut Application, people: std::ops::Range<u32>, now: u64) {
    for id in people {
        app.member_came_at(SERVER, id.to_string(), Some("x".into()), Some(now), now);
    }
}

#[test]
fn a_join_rush_is_told_once_and_only_when_switched_on() {
    let mut app = granting(permission::KICK_MEMBERS);
    join(&mut app, 100..120, START);
    assert_eq!(app.state.notice, None, "off unless chosen");

    app.dispatch(Action::JoinRush(Some(5)));
    // Those of two minutes later aren't together with the first ones.
    let later = START + 120_000;
    join(&mut app, 200..204, later);
    assert_eq!(app.state.notice, None);
    join(&mut app, 204..205, later);
    let told = "Many people are joining Test: 5 in the last minute.";
    assert_eq!(app.state.notice.take().as_deref(), Some(told));
    join(&mut app, 205..230, later + 1_000);
    assert_eq!(app.state.notice, None, "quiet for a while");
    join(&mut app, 300..305, later + 11 * 60_000);
    assert_eq!(app.state.notice.take().as_deref(), Some(told));

    app.dispatch(Action::JoinRush(None));
    join(&mut app, 400..450, later + 60 * 60_000);
    assert_eq!(app.state.notice, None);
}

#[test]
fn a_server_this_account_doesnt_moderate_warns_of_nothing() {
    let mut app = granting(0);
    app.dispatch(Action::JoinRush(Some(3)));
    join(&mut app, 100..150, START);
    assert_eq!(app.state.notice, None);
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

fn compared(app: &Application) -> Option<&RoleCompare> {
    let settings = app.state.server_settings.as_ref().unwrap();
    settings.role_compare.as_ref()
}

#[test]
fn two_roles_show_what_differs_in_permissions_and_channels() {
    let mut app = granting(permission::MANAGE_ROLES | permission::KICK_MEMBERS);
    let rights = |id: &str, allow: u64, deny: u64| json!({"id": id, "type": 0, "allow": allow.to_string(), "deny": deny.to_string()});
    change_server(&mut app, |server| {
        let changed = |channel: &str| match channel {
            "11" => json!([
                rights("20", permission::SEND_MESSAGES, 0),
                rights("30", 0, permission::SEND_MESSAGES)
            ]),
            "13" => json!([
                rights("20", 0, permission::SEND_MESSAGES),
                rights("30", 0, permission::SEND_MESSAGES)
            ]),
            _ => json!([]),
        };
        for channel in &mut server.text_channels {
            channel.overwrites = Arc::new(
                changed(&channel.id)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|rights| backcord_discord::ready::Overwrite {
                        id: rights["id"].as_str().unwrap().into(),
                        member: false,
                        allow: rights["allow"].as_str().unwrap().parse().unwrap(),
                        deny: rights["deny"].as_str().unwrap().parse().unwrap(),
                    })
                    .collect(),
            );
        }
    });
    open(&mut app, SettingsSection::Roles);
    let send = permission::SEND_MESSAGES;
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Roles,
        result: Ok(ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Mods", 2, permission::KICK_MEMBERS | send),
                role("30", "Helpers", 1, send),
                role("10", "@everyone", 0, 0),
            ],
            ..Default::default()
        })),
    });
    let ask = |left: &str, right: &str| {
        let roles = [left.to_owned(), right.to_owned()];
        Action::Roles(RoleInput::Compare(Some(roles)))
    };
    assert!(app.dispatch(ask("20", "30")).is_empty(), "nothing is asked");
    let panel = compared(&app).unwrap();
    let differ: Vec<_> = panel
        .permissions
        .iter()
        .filter(|one| one.has[0] != one.has[1])
        .map(|one| (one.bit, one.has))
        .collect();
    let kick = permission::KICK_MEMBERS.trailing_zeros();
    assert_eq!(differ, [(kick, [true, false])]);
    assert_eq!(
        panel.channels,
        [ComparedChannel {
            name: "#general".into(),
            category: false,
            rights: vec![(send.trailing_zeros(), [Some(true), Some(false)])],
        }]
    );
    assert_eq!(panel.same, ["#memes"]);
    app.dispatch(Action::Roles(RoleInput::Compare(None)));
    assert_eq!(compared(&app), None);
    // A role that isn't there opens nothing.
    app.dispatch(ask("20", "999"));
    assert_eq!(compared(&app), None);
}

fn backup(app: &Application) -> &BackupPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Backup(page)) => page,
        _ => panic!("Server Backup isn't open"),
    }
}

#[test]
fn a_backup_is_made_one_at_a_time_and_its_changes_show() {
    let mut app = granting(permission::MANAGE_GUILD);
    assert!(open(&mut app, SettingsSection::Backup).is_empty());
    let run =
        |work: &BackupWork| Action::ServerBackup(BackupInput::Run(SERVER.to_owned(), work.clone()));
    let done = |work: &BackupWork, result| Event::ServerBackupDone {
        server: SERVER.into(),
        work: work.clone(),
        result,
    };
    let save = BackupWork::Save(PathBuf::from("a.json"));
    assert!(matches!(
        app.dispatch(run(&save)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ServerBackup { server, work }))]
            if server == SERVER && *work == save
    ));
    assert!(app.dispatch(run(&save)).is_empty(), "one at a time");
    app.apply(done(
        &save,
        Ok(BackupDone::Saved {
            roles: 3,
            channels: 5,
        }),
    ));
    assert_eq!(backup(&app).busy, None);
    assert_eq!(backup(&app).saved.as_ref().unwrap().channels, 5);

    let compare = BackupWork::Compare(PathBuf::from("a.json"));
    app.dispatch(run(&compare));
    assert_eq!(backup(&app).saved, None);
    let changes = vec![BackupChange {
        item: BackupItem::Role,
        name: "Mods".into(),
        changed: BackupChanged::Added,
    }];
    app.apply(done(
        &compare,
        Ok(BackupDone::Compared { taken: 9, changes }),
    ));
    let seen = backup(&app).seen.as_ref().unwrap();
    assert_eq!((seen.taken, seen.changes.len()), (9, 1));

    app.dispatch(run(&save));
    app.apply(done(&save, Err("full".into())));
    assert_eq!(backup(&app).error.as_deref(), Some("full"));
    // A file picked for a server whose settings closed since does nothing.
    let other = BackupInput::Run("discord:11".into(), save);
    assert!(app.dispatch(Action::ServerBackup(other)).is_empty());
}
