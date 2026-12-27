//! Undo Moderation Actions: what's kept once Discord took it, what puts it
//! back, and what isn't undone.

use super::*;
use crate::chat::{
    BulkAction, ChannelOverwrite, MemberChange, OverwriteChange, PacedKind, PacedStep,
};

const SERVER: &str = "discord:10";
const LOUNGE: &str = "discord:10:12";
const DEN: &str = "discord:10:13";

fn on() -> Application {
    let mut app = member_server(&["30"]);
    app.dispatch(Action::ModUndo(ModUndoInput::On(true)));
    app
}

fn step(user: &str, change: MemberChange) -> PacedStep {
    PacedStep::Member {
        server: SERVER.into(),
        user: user.into(),
        change,
    }
}

fn role(add: bool) -> MemberChange {
    MemberChange::Role {
        role: "20".into(),
        add,
    }
}

fn time_out(until_ms: Option<u64>) -> MemberChange {
    MemberChange::Timeout {
        until_ms,
        reason: String::new(),
    }
}

/// Asks for a change to someone, as their menu does.
fn change(app: &mut Application, place: &str, user: &str, change: MemberChange) -> Vec<Effect> {
    app.dispatch(Action::ChangeMember {
        place: place.into(),
        user: user.into(),
        change,
    })
}

/// Discord takes them.
fn took(app: &mut Application, went: Vec<PacedStep>) {
    let failed = vec![];
    app.apply(Event::ChangesMade { went, failed });
}

/// Undoes the last one: what's asked for.
fn undo(app: &mut Application) -> Vec<(PacedKind, Vec<PacedStep>)> {
    let id = app.last_mod_done(None).expect("something to undo").id;
    app.dispatch(Action::ModUndo(ModUndoInput::Undo(id)))
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Paced { kind, steps })) => {
                Some((kind, steps))
            }
            _ => None,
        })
        .collect()
}

/// Notes an effect as one of this account's own actions gives it.
fn asked(app: &mut Application, command: DiscordCommand) {
    let before = app
        .mod_undo_before(&Action::MoveEach(vec![]))
        .expect("it's on");
    app.mod_undo_note(&before, &[Effect::Backend(Command::Discord(command))]);
}

#[test]
fn a_role_taken_is_given_back_once_discord_took_it() {
    let mut app = on();
    assert!(!change(&mut app, SERVER, "4", role(false)).is_empty());
    assert!(app.last_mod_done(None).is_none(), "not answered yet");
    took(&mut app, vec![step("4", role(false))]);
    let done = app.last_mod_done(Some(SERVER)).unwrap();
    assert_eq!(done.what, ModWhat::RoleTaken("Crew".into()));
    assert_eq!(done.names, ["Dave"]);
    assert!(app.last_mod_done(Some("discord:11")).is_none());
    assert_eq!(
        undo(&mut app),
        [(PacedKind::Members, vec![step("4", role(true))])]
    );
    assert!(app.last_mod_done(None).is_none(), "undone once");
}

#[test]
fn nothing_is_kept_off_refused_or_of_what_a_plug_in_does() {
    let mut app = member_server(&["30"]);
    change(&mut app, SERVER, "4", role(false));
    took(&mut app, vec![step("4", role(false))]);
    assert!(app.last_mod_done(None).is_none(), "off");

    let mut app = on();
    change(&mut app, SERVER, "4", role(false));
    app.apply(Event::ChangesMade {
        went: vec![],
        failed: vec![step("4", role(false))],
    });
    assert!(app.last_mod_done(None).is_none(), "refused");

    // As the voice plug-ins change members: no action of the person's.
    app.change_member(SERVER.into(), "4".into(), role(false));
    took(&mut app, vec![step("4", role(false))]);
    assert!(app.last_mod_done(None).is_none(), "not theirs");

    change(&mut app, SERVER, "4", role(false));
    took(&mut app, vec![step("4", role(false))]);
    assert!(app.last_mod_done(None).is_some());
    app.dispatch(Action::ModUndo(ModUndoInput::On(false)));
    assert!(app.last_mod_done(None).is_none(), "turned off");
}

#[test]
fn a_kick_and_a_disconnect_have_no_undo_and_a_ban_is_lifted() {
    let mut app = on();
    for change in [
        MemberChange::Kick {
            reason: String::new(),
        },
        MemberChange::Move(None),
    ] {
        let user = "4".to_owned();
        let server = SERVER.to_owned();
        asked(
            &mut app,
            DiscordCommand::Member {
                server,
                user,
                change: change.clone(),
            },
        );
        took(&mut app, vec![step("4", change)]);
        assert!(app.last_mod_done(None).is_none());
    }
    let ban = MemberChange::Ban {
        delete_seconds: 0,
        reason: "spam".into(),
    };
    // One who isn't a member may have been banned by someone else before.
    let stranger = DiscordCommand::Member {
        server: SERVER.into(),
        user: "55".into(),
        change: ban.clone(),
    };
    asked(&mut app, stranger);
    took(&mut app, vec![step("55", ban.clone())]);
    assert!(app.last_mod_done(None).is_none());
    asked(
        &mut app,
        DiscordCommand::Member {
            server: SERVER.into(),
            user: "4".into(),
            change: ban.clone(),
        },
    );
    took(&mut app, vec![step("4", ban)]);
    assert_eq!(app.last_mod_done(None).unwrap().what, ModWhat::Banned);
    let lift = MemberChange::Unban {
        reason: "spam".into(),
    };
    assert_eq!(
        undo(&mut app),
        [(PacedKind::Members, vec![step("4", lift)])]
    );
}

#[test]
fn a_ban_lifted_by_anyone_is_no_longer_offered() {
    let mut app = on();
    let ban = MemberChange::Ban {
        delete_seconds: 0,
        reason: String::new(),
    };
    let command = DiscordCommand::Member {
        server: SERVER.into(),
        user: "4".into(),
        change: ban.clone(),
    };
    asked(&mut app, command);
    took(&mut app, vec![step("4", ban)]);
    assert!(app.last_mod_done(None).is_some());
    app.apply(Event::Unbanned {
        server: SERVER.into(),
        user: "4".into(),
        result: Ok(()),
    });
    assert!(app.last_mod_done(None).is_none());
}

/// Tells that the last paced job ended.
fn job_over(app: &mut Application, stopped: bool) {
    app.apply(Event::PacedDone {
        kind: PacedKind::Members,
        done: 0,
        total: 1,
        failures: vec![],
        stopped,
        jobs: 1,
    });
}

#[test]
fn an_undo_stopped_or_refused_can_be_asked_for_again() {
    let mut app = on();
    change(&mut app, SERVER, "4", role(false));
    took(&mut app, vec![step("4", role(false))]);
    let id = app.last_mod_done(None).unwrap().id;
    undo(&mut app);
    assert!(app.last_mod_done(None).is_none(), "on its way");
    job_over(&mut app, true);
    assert_eq!(app.last_mod_done(None).unwrap().id, id, "stopped");

    undo(&mut app);
    app.apply(Event::ChangesMade {
        went: vec![],
        failed: vec![step("4", role(true))],
    });
    assert_eq!(app.last_mod_done(None).unwrap().id, id, "refused");
    job_over(&mut app, false);

    undo(&mut app);
    took(&mut app, vec![step("4", role(true))]);
    job_over(&mut app, false);
    assert!(app.last_mod_done(None).is_none(), "undone");
}

#[test]
fn what_a_stopped_job_didnt_send_isnt_kept_for_a_plug_ins() {
    let mut app = on();
    let mut held = change(&mut app, SERVER, "4", role(false));
    held.extend(change(&mut app, SERVER, "7", role(true)));
    // Held by the window, they go as one job, which is stopped.
    let sent = app.pace(held);
    assert!(sent.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Paced { steps, .. })) if steps.len() == 2
    )));
    job_over(&mut app, true);
    app.change_member(SERVER.into(), "4".into(), role(false));
    took(&mut app, vec![step("4", role(false))]);
    assert!(app.last_mod_done(None).is_none());
}

#[test]
fn an_answer_after_the_rest_was_undone_is_told_of_anew() {
    let mut app = on();
    let until = crate::clock::now_ms() + 86_400_000;
    for user in ["4", "7"] {
        let command = DiscordCommand::Member {
            server: SERVER.into(),
            user: user.into(),
            change: time_out(Some(until)),
        };
        asked(&mut app, command);
    }
    took(&mut app, vec![step("4", time_out(Some(until)))]);
    let first = app.last_mod_done(None).unwrap().id;
    undo(&mut app);
    took(&mut app, vec![step("7", time_out(Some(until)))]);
    let late = app.last_mod_done(None).unwrap();
    assert!(late.id > first, "the bar tells of it too");
    assert_eq!(late.names, ["Hal"]);
}

#[test]
fn a_role_of_someone_unknown_isnt_kept() {
    let mut app = on();
    let command = DiscordCommand::Member {
        server: SERVER.into(),
        user: "55".into(),
        change: role(true),
    };
    asked(&mut app, command);
    took(&mut app, vec![step("55", role(true))]);
    assert!(app.last_mod_done(None).is_none());
}

#[test]
fn several_timed_out_go_back_to_the_timeouts_they_had() {
    let mut app = on();
    let had = app.timed_out_until(SERVER, "7").expect("Hal's timeout");
    let action = BulkAction::Timeout {
        until_ms: crate::clock::now_ms() + 86_400_000,
        reason: "raid".into(),
    };
    asked(
        &mut app,
        DiscordCommand::MembersBulk {
            server: SERVER.into(),
            users: ["3", "4", "7"].map(str::to_owned).to_vec(),
            action: action.clone(),
        },
    );
    app.apply(Event::MembersBulkDone {
        server: SERVER.into(),
        action,
        succeeded: 2,
        failed: vec!["3".into()],
        why: None,
    });
    let done = app.last_mod_done(None).unwrap();
    assert_eq!((&done.what, done.names.len()), (&ModWhat::TimedOut, 2));
    let steps = vec![step("4", time_out(None)), step("7", time_out(Some(had)))];
    assert_eq!(undo(&mut app), [(PacedKind::Members, steps)]);
}

#[test]
fn someone_moved_goes_back_unless_moved_again_since() {
    let mut app = on();
    let there = || MemberChange::Move(Some(DEN.into()));
    change(&mut app, LOUNGE, "4", there());
    took(&mut app, vec![step("4", there())]);
    assert_eq!(
        app.last_mod_done(None).unwrap().what,
        ModWhat::Moved("Den".into())
    );
    assert_eq!(
        undo(&mut app),
        [(
            PacedKind::Move,
            vec![step("4", MemberChange::Move(Some(LOUNGE.into())))]
        )]
    );

    change(&mut app, LOUNGE, "4", there());
    took(&mut app, vec![step("4", there())]);
    // Another moderator puts them in Vault.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let people = snapshot.voice.remove("12").unwrap();
    snapshot.voice.insert("14".into(), people);
    app.apply(Event::Discord(Arc::new(snapshot)));
    assert!(undo(&mut app).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Not undone: it was changed again since.")
    );
}

#[test]
fn a_channels_permissions_go_back_whole() {
    let mut app = on();
    let was = app.snapshot_overwrites(DEN).unwrap();
    let put = ChannelOverwrite {
        id: "20".into(),
        member: false,
        allow: 1 << 20,
        deny: 0,
    };
    asked(
        &mut app,
        DiscordCommand::ChangeOverwrites {
            room: DEN.into(),
            change: OverwriteChange::Put(vec![put.clone()]),
        },
    );
    app.apply(Event::OverwritesChanged {
        room: DEN.into(),
        result: Ok(()),
    });
    let done = app.last_mod_done(None).unwrap();
    assert_eq!(done.what, ModWhat::Rights);
    assert_eq!(done.names, ["Den"]);
    assert_eq!(
        undo(&mut app),
        [(
            PacedKind::Channels,
            vec![PacedStep::Overwrites {
                room: DEN.into(),
                rights: was.clone(),
                replace: true,
                expects: Some(copied_rights(&was, &[put], false)),
            }]
        )]
    );
}

#[test]
fn another_accounts_actions_arent_offered() {
    let mut app = on();
    change(&mut app, SERVER, "4", role(false));
    took(&mut app, vec![step("4", role(false))]);
    let id = app.last_mod_done(None).unwrap().id;
    app.state.discord_user = Some("2".into());
    assert!(app.last_mod_done(None).is_none());
    let effects = app.dispatch(Action::ModUndo(ModUndoInput::Undo(id)));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Paced { .. }))
    )));
}
