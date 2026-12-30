//! What works on many roles, people or rooms at once: Manage Members' From a
//! List, the lists of powerful and unused roles, and Channel Templates.

use serde_json::json;

use super::*;
use crate::chat::{
    ChannelKind, JoinMethod, ListedMember, MemberChange, MemberLookup, PacedKind, PacedStep,
    RoleDetail, RoleMember, RoomNotMade, ServerRoles, ServerSettingsPage, SettingsSection,
};
use backcord_discord::ready::permission;

const SERVER: &str = "discord:10";

/// The fixture's server, her role granting `bits`.
fn granting(bits: u64) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_role(&json!({"id": "20", "name": "Mods", "position": 2,
                                "permissions": bits.to_string()}));
    });
    app.state.discord_online = true;
    app
}

/// Roles, with Helpers, which she may give, open.
fn helpers() -> Application {
    let mut app = granting(permission::MANAGE_ROLES);
    app.dispatch(Action::OpenServerSettings(SERVER.into()));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Roles));
    let role = |id: &str, name: &str, position, permissions| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        permissions,
        ..Default::default()
    };
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Roles,
        result: Ok(ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Mods", 2, permission::MANAGE_ROLES),
                role("30", "Helpers", 1, 0),
                role("10", "@everyone", 0, 0),
            ],
            ..Default::default()
        })),
    });
    app.dispatch(Action::Roles(RoleInput::Open(Some("30".into()))));
    app
}

fn roles(app: &Application) -> &RolesPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Roles(page)) => page,
        _ => panic!("Roles isn't open"),
    }
}

fn many(app: &Application) -> &ManyMembers {
    roles(app).many.as_ref().expect("the dialog")
}

fn put(app: &mut Application, input: ManyInput) -> Vec<Effect> {
    app.dispatch(Action::Roles(RoleInput::Many(input)))
}

fn member(id: &str, held: &[&str]) -> ListedMember {
    ListedMember {
        person: RoleMember {
            id: id.into(),
            name: format!("user{id}"),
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

/// Finds 5 and 6, who don't hold Helpers, and 7, who does; 8 is nobody.
fn found(app: &mut Application) {
    put(app, ManyInput::Open);
    put(app, ManyInput::Text("5, 6 7 8".into()));
    let effects = put(app, ManyInput::Find);
    let [Effect::Backend(Command::Discord(DiscordCommand::MembersByList { server, entries }))] =
        effects.as_slice()
    else {
        panic!("{} effects", effects.len());
    };
    assert_eq!(server, SERVER);
    assert_eq!(*entries, ["5", "6", "7", "8"]);
    assert!(put(app, ManyInput::Find).is_empty(), "asked once");
    app.apply(Event::MembersListed {
        server: SERVER.into(),
        entries: entries.clone(),
        result: Ok(MemberLookup {
            found: vec![member("5", &[]), member("6", &[]), member("7", &["30"])],
            unmatched: vec!["8 (no member found)".into()],
        }),
    });
}

fn names<'m>(members: impl Iterator<Item = &'m ListedMember>) -> Vec<&'m str> {
    members.map(|member| member.person.name.as_str()).collect()
}

fn step(user: &str, add: bool) -> PacedStep {
    PacedStep::Member {
        server: SERVER.into(),
        user: user.into(),
        change: MemberChange::Role {
            role: "30".into(),
            add,
        },
    }
}

fn sent(effects: &[Effect]) -> Vec<PacedStep> {
    match effects {
        [
            Effect::Backend(Command::Discord(DiscordCommand::Paced {
                kind: PacedKind::Members,
                steps,
            })),
        ] => steps.clone(),
        other => panic!("{} effects", other.len()),
    }
}

/// The job's answers: who went, whom Discord refused with why, and the end.
fn over(app: &mut Application, went: &[&str], failed: &[(&str, &str)], total: usize) {
    let steps = |users: Vec<&str>| users.into_iter().map(|user| step(user, true)).collect();
    app.apply(Event::ChangesMade {
        went: steps(went.to_vec()),
        failed: steps(failed.iter().map(|(user, _)| *user).collect()),
    });
    app.apply(Event::PacedDone {
        kind: PacedKind::Members,
        done: went.len(),
        total,
        failures: failed.iter().map(|(_, why)| (*why).to_owned()).collect(),
        stopped: went.len() + failed.len() < total,
        jobs: 0,
    });
}

#[test]
fn a_list_of_people_is_shown_before_a_role_is_given() {
    let mut app = helpers();
    found(&mut app);
    assert_eq!(names(many(&app).changes()), ["user5", "user6"]);
    assert_eq!(names(many(&app).already()), ["user7"]);
    put(&mut app, ManyInput::Adding(false));
    assert_eq!(names(many(&app).changes()), ["user7"]);
    put(&mut app, ManyInput::Adding(true));
    let steps = sent(&put(&mut app, ManyInput::Send));
    assert_eq!(steps, [step("5", true), step("6", true)]);
    assert!(put(&mut app, ManyInput::Send).is_empty(), "one at a time");
}

#[test]
fn those_discord_refused_are_named_with_why_and_can_go_again() {
    let mut app = helpers();
    found(&mut app);
    put(&mut app, ManyInput::Send);
    over(&mut app, &["5"], &[("6", "Missing Permissions")], 2);
    let done = many(&app).done.clone().expect("how it went");
    assert_eq!(done.went, 1);
    assert_eq!(
        done.failed,
        [("user6".to_owned(), "Missing Permissions".to_owned())]
    );
    assert!(done.missed.is_empty());
    let steps = sent(&put(&mut app, ManyInput::Send));
    assert_eq!(steps, [step("6", true)], "only who is left");
}

#[test]
fn those_not_reached_before_stop_are_named() {
    let mut app = helpers();
    found(&mut app);
    put(&mut app, ManyInput::Send);
    // Closed while it goes on, and opened again.
    put(&mut app, ManyInput::Close);
    assert!(many(&app).hidden);
    put(&mut app, ManyInput::Open);
    assert!(!many(&app).hidden && many(&app).sending());
    over(&mut app, &["5"], &[], 2);
    let done = many(&app).done.clone().expect("how it went");
    assert_eq!(done.missed, ["user6"]);
    put(&mut app, ManyInput::Close);
    assert!(roles(&app).many.is_none());
}

#[test]
fn a_role_she_may_not_give_takes_no_list() {
    let mut app = helpers();
    app.dispatch(Action::Roles(RoleInput::Open(Some("20".into()))));
    put(&mut app, ManyInput::Open);
    assert!(roles(&app).many.is_none(), "her own highest role");
}

#[test]
fn an_empty_or_unanswered_list_says_so() {
    let mut app = helpers();
    put(&mut app, ManyInput::Open);
    assert!(put(&mut app, ManyInput::Find).is_empty());
    assert!(many(&app).error.is_some());
    put(&mut app, ManyInput::Text("5".into()));
    assert!(many(&app).error.is_none());
    put(&mut app, ManyInput::Find);
    app.apply(Event::MembersListed {
        server: SERVER.into(),
        entries: vec!["5".into()],
        result: Err("no".into()),
    });
    assert!(!many(&app).finding && many(&app).error.is_some());
}

#[test]
fn the_lists_of_roles_ask_discord_nothing() {
    let mut app = helpers();
    for (report, heading, name) in [
        (RoleReport::Powerful, "CAN CHANGE THE SERVER", "Mods"),
        (RoleReport::Unused, "NOBODY HOLDS THEM", "Mods"),
    ] {
        let effects = app.dispatch(Action::Roles(RoleInput::Report(Some(report))));
        assert!(effects.is_empty());
        assert_eq!(roles(&app).report, Some(report));
        let (first, listed) = &app.role_report(report).parts[0];
        assert_eq!((*first, listed[0].name.as_str()), (heading, name));
    }
    app.dispatch(Action::Roles(RoleInput::Open(Some("20".into()))));
    assert_eq!(roles(&app).report, None, "a role opened puts it away");
}

/// A list kept is the one worked out anew, and is made again once the roles
/// or a channel changed.
#[test]
fn a_kept_list_of_roles_follows_what_it_was_made_from() {
    let mut app = helpers();
    let mut kept = KeptReport::default();
    let first = app.role_report_kept(RoleReport::Unused, &mut kept);
    assert_eq!(*first, app.role_report(RoleReport::Unused));
    let again = app.role_report_kept(RoleReport::Unused, &mut kept);
    assert!(Arc::ptr_eq(&first, &again), "not worked out twice");
    let other = app.role_report_kept(RoleReport::Powerful, &mut kept);
    assert_eq!(*other, app.role_report(RoleReport::Powerful));

    // A channel's permissions name Helpers now.
    app.role_report_kept(RoleReport::Unused, &mut kept);
    change_server(&mut app, |server| {
        server.put_channel(&json!({
            "id": "11", "type": 0, "name": "general", "position": 0,
            "permission_overwrites": [{"id": "30", "type": 0, "allow": "1024", "deny": "0"}],
        }));
    });
    let now = app.role_report_kept(RoleReport::Unused, &mut kept);
    assert_eq!(*now, app.role_report(RoleReport::Unused));
    assert_ne!(now, first);

    // Helpers is held.
    app.apply(Event::RoleHolders {
        server: SERVER.into(),
        role: "30".into(),
        result: Ok(vec![]),
        count: Some(4),
    });
    let held = app.role_report_kept(RoleReport::Unused, &mut kept);
    assert_eq!(*held, app.role_report(RoleReport::Unused));
    assert_ne!(held, now);
}

#[test]
fn the_servers_roles_kept_follow_the_server() {
    let mut app = granting(permission::MANAGE_ROLES);
    let mut kept = KeptRoles::default();
    let first = app.server_roles_kept(SERVER, &mut kept);
    assert_eq!(*first, *app.server_roles(SERVER));
    assert!(Arc::ptr_eq(
        &first,
        &app.server_roles_kept(SERVER, &mut kept)
    ));
    change_server(&mut app, |server| {
        server.put_role(&json!({"id": "60", "name": "New", "position": 5, "permissions": "0"}));
    });
    let now = app.server_roles_kept(SERVER, &mut kept);
    assert_eq!(*now, *app.server_roles(SERVER));
    assert_eq!(now[0].name, "New");
}

fn make(app: &mut Application, text: &str) -> Vec<Effect> {
    app.dispatch(Action::RoomTemplate(RoomTemplateInput::Make {
        server: SERVER.into(),
        text: text.into(),
    }))
}

#[test]
fn a_template_is_made_one_at_a_time_where_she_may_create_channels() {
    let text = "= Games\n# chat\n> Lounge";
    let mut app = granting(permission::KICK_MEMBERS);
    assert!(!app.room_plan(SERVER, text).ready());
    assert!(make(&mut app, text).is_empty(), "she may not");

    let mut app = granting(permission::MANAGE_CHANNELS);
    let plan = app.room_plan(SERVER, text);
    assert!(plan.ready());
    assert_eq!(plan.have, 5, "its category too");
    assert!(make(&mut app, "! news").is_empty(), "no Community server");
    let effects = make(&mut app, text);
    let [Effect::Backend(Command::Discord(DiscordCommand::MakeRooms { server, rooms }))] =
        effects.as_slice()
    else {
        panic!("{} effects", effects.len());
    };
    assert_eq!(server, SERVER);
    let kinds: Vec<_> = rooms
        .iter()
        .map(|room| (room.kind, room.category))
        .collect();
    assert_eq!(
        kinds,
        [
            (ChannelKind::Category, None),
            (ChannelKind::Text, Some(0)),
            (ChannelKind::Voice, Some(0)),
        ]
    );
    assert!(make(&mut app, text).is_empty(), "not twice");

    let failed = vec![RoomNotMade {
        name: "chat".into(),
        why: "No".into(),
    }];
    let told = |ended| Event::RoomsMade {
        server: SERVER.into(),
        done: 1,
        failed: failed.clone(),
        ended,
    };
    app.apply(told(false));
    assert!(matches!(
        app.dispatch(Action::RoomTemplate(RoomTemplateInput::Stop))
            .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::StopMakingRooms
        ))]
    ));
    app.dispatch(Action::RoomTemplate(RoomTemplateInput::Forget));
    assert!(app.state.room_run.is_some(), "it still goes on");
    app.apply(told(true));
    let run = app.state.room_run.as_ref().expect("how it went");
    assert_eq!((run.done, run.failed.len(), run.missed()), (1, 1, 1));
    app.dispatch(Action::RoomTemplate(RoomTemplateInput::Forget));
    assert!(app.state.room_run.is_none());
}

#[test]
fn a_servers_channels_are_written_as_a_template() {
    let app = granting(permission::MANAGE_CHANNELS);
    assert_eq!(
        app.rooms_as_template(SERVER),
        "= Talk\n# general\n# news\n# memes\n> Lounge\n"
    );
}
