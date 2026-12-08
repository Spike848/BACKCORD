//! The composer's Extra Features: Reply Ping Control, Text Replace, Silent
//! Message Toggle, Add Attachments and Scheduled Messages.

use super::*;

/// `connected()` with a Discord channel selected, online, holding Bob's
/// message "d:5" and Alice's "d:6".
fn discord_channel() -> Application {
    let mut app = connected();
    app.state.rooms = vec![Arc::new(ChatRoom {
        id: crate::discord::room_id("10", "11"),
        network: Network::Discord,
        capabilities: Network::Discord.capabilities(),
        ..preview_room("x", "general", false, 3)
    })];
    app.state.discord_online = true;
    app.state.selected = Some(app.state.rooms[0].id.clone());
    let mut bobs = message("d:5", false);
    bobs.sender = crate::discord::sender_id("200000000000000002");
    let mut own = message("d:6", true);
    own.attachments = vec![crate::chat::Attachment {
        name: "kept.txt".into(),
        size: Some(1),
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placement: crate::chat::Placement::default(),
        spoiler: false,
        video: false,
        gif: None,
        url: None,
        description: None,
    }];
    own.own_files = 1;
    app.state.messages = Arc::new(timeline(vec![bobs, own]));
    app
}

fn reply_pings(app: &Application) -> bool {
    match app.state.compose() {
        Some(Compose::Reply { ping, .. }) => *ping,
        _ => panic!("not replying"),
    }
}

#[test]
fn reply_ping_control_decides_by_whom_a_reply_answers() {
    use crate::extras::{ReplyPingMode, ReplyPings, set_reply_pings};
    let mut app = discord_channel();
    app.dispatch(Action::ReplyPing(true));
    app.dispatch(Action::Reply("d:5".into()));
    assert!(reply_pings(&app), "off, the usual");
    set_reply_pings(ReplyPings {
        mode: ReplyPingMode::Never,
        ..ReplyPings::OFF
    });
    app.dispatch(Action::Reply("d:5".into()));
    assert!(!reply_pings(&app), "never");
    set_reply_pings(ReplyPings {
        mode: ReplyPingMode::Never,
        always: crate::extras::user_ids("200000000000000002, 3"),
        never: Vec::new(),
    });
    app.dispatch(Action::Reply("d:5".into()));
    assert!(reply_pings(&app), "Bob is always mentioned");
    set_reply_pings(ReplyPings {
        mode: ReplyPingMode::Always,
        always: vec!["200000000000000002".into()],
        never: vec!["200000000000000002".into()],
    });
    app.dispatch(Action::Reply("d:5".into()));
    assert!(!reply_pings(&app), "never wins over always");
    set_reply_pings(ReplyPings::OFF);
}

#[test]
fn text_replace_and_the_silent_bell_change_what_goes() {
    use crate::text_replace::{Rule, set_rules};
    let mut app = discord_channel();
    set_rules(&[Rule {
        find: r"\bty\b".into(),
        replace: "thank you".into(),
        regex: true,
    }]);
    app.dispatch(Action::SetDraft("ty Bob".into()));
    let Command::Send { body, options, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "thank you Bob");
    assert!(!options.silent);
    set_rules(&[]);
    app.state.sending = None;
    app.dispatch(Action::SilentSend(true));
    app.dispatch(Action::SetDraft("quiet".into()));
    let Command::Send { body, options, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "quiet");
    assert!(options.silent, "the bell sends it silently");
}

#[test]
fn an_edit_adds_files_after_those_it_keeps() {
    let mut app = discord_channel();
    let folder = std::env::temp_dir().join(format!("backcord-add-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let added = folder.join("added.txt");
    std::fs::write(&added, "more").unwrap();
    // Not while nothing is edited.
    app.dispatch(Action::AddEditFiles(vec![added.clone()]));
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::AddEditFiles(vec![
        added.clone(),
        folder.join("missing"),
    ]));
    let edit = app.state.edit().expect("editing");
    assert_eq!(edit.added.len(), 1);
    assert!(app.state.notice.is_some(), "a file that can't go says why");
    // An edit that only adds files saves, and they go with it.
    let effects = app.dispatch(Action::SaveEdit);
    match effects.as_slice() {
        [Effect::Backend(Command::Edit { added, removed, .. })] => {
            assert!(removed.is_empty());
            assert_eq!(added.len(), 1);
        }
        _ => panic!("the edit didn't go"),
    }
    // One taken off again leaves nothing to save.
    app.state.sending = None;
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::AddEditFiles(vec![added]));
    app.dispatch(Action::RemoveEditAdded(0));
    assert!(app.dispatch(Action::SaveEdit).is_empty());
    assert!(app.state.edit().is_none(), "nothing changed, so it closes");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_scheduled_message_waits_for_its_time_then_goes() {
    let mut app = discord_channel();
    app.dispatch(Action::SetDraft("good morning".into()));
    app.dispatch(Action::Schedule(ScheduleAction::Open));
    let dialog = app.state.scheduled.dialog.clone().expect("the dialog");
    assert_eq!(dialog.text, "good morning");
    assert_eq!(dialog.place, "general");
    app.dispatch(Action::Schedule(ScheduleAction::Date("2001-01-01".into())));
    app.dispatch(Action::Schedule(ScheduleAction::Time("09:00".into())));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert_eq!(
        app.state
            .scheduled
            .dialog
            .as_ref()
            .and_then(|dialog| dialog.error),
        Some("Pick a time in the future.")
    );
    app.dispatch(Action::Schedule(ScheduleAction::Time("nine".into())));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert!(app.state.scheduled.dialog.as_ref().unwrap().error.is_some());
    app.dispatch(Action::Schedule(ScheduleAction::In(30)));
    app.dispatch(Action::Schedule(ScheduleAction::Silent(true)));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert!(app.state.scheduled.dialog.is_none());
    assert_eq!(app.state.draft(), "", "the composer leaves it");
    let waiting = app.state.scheduled.list[0].clone();
    assert!(waiting.silent && waiting.text == "good morning");
    assert!(waiting.due_ms > crate::clock::now_ms());
    assert!(
        app.dispatch(Action::Schedule(ScheduleAction::Due))
            .is_empty()
    );

    // Edited, then come due: it goes silently.
    app.dispatch(Action::Schedule(ScheduleAction::Edit(waiting.id)));
    app.dispatch(Action::Schedule(ScheduleAction::Text(
        "good evening".into(),
    )));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert_eq!(app.state.scheduled.list.len(), 1);
    app.state.scheduled.list[0].due_ms = 0;
    let Command::Send {
        body,
        options,
        room,
        ..
    } = send_command(app.dispatch(Action::Schedule(ScheduleAction::Due)))
    else {
        unreachable!()
    };
    assert_eq!(
        (body.as_str(), room.as_str()),
        ("good evening", "discord:10:11")
    );
    assert!(options.silent);
    assert!(app.state.scheduled.list.is_empty());
    assert_eq!(app.state.draft(), "", "the composer is as it was");

    // Missed while closed: it waits to be asked, then goes or is dropped.
    app.state.sending = None;
    for (id, text) in [(7, "seven"), (8, "eight")] {
        app.state.scheduled.list.push(ScheduledMessage {
            id,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: text.into(),
            silent: false,
            due_ms: 1,
        });
        app.state.scheduled.missed.push(id);
    }
    assert!(
        app.dispatch(Action::Schedule(ScheduleAction::Due))
            .is_empty()
    );
    app.dispatch(Action::Schedule(ScheduleAction::DropMissed(Some(7))));
    let Command::Send { body, .. } =
        send_command(app.dispatch(Action::Schedule(ScheduleAction::SendMissed(None))))
    else {
        unreachable!()
    };
    assert_eq!(body, "eight");
    assert!(app.state.scheduled.list.is_empty() && app.state.scheduled.missed.is_empty());
}
