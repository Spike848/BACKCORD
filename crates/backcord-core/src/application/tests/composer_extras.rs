//! The composer's Extra Features: Reply Ping Control, Text Replace, Silent
//! Message Toggle, Add Attachments and Scheduled Messages.

use super::*;

/// `connected()` with a Discord channel selected, online, holding Bob's
/// message "d:5" and Alice's "d:6".
pub(super) fn discord_channel() -> Application {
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
        placeholder: None,
        shown_size: None,
        placement: crate::chat::Placement::default(),
        spoiler: false,
        video: false,
        gif: None,
        url: None,
        description: None,
        ..Default::default()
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
    app.state.saving.clear();
    app.dispatch(Action::CancelEdit);
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::AddEditFiles(vec![added]));
    app.dispatch(Action::RemoveEditAdded(0));
    assert!(app.dispatch(Action::SaveEdit).is_empty());
    assert!(app.state.edit().is_none(), "nothing changed, so it closes");
    let _ = std::fs::remove_dir_all(folder);
}

/// A link's picture counted as a file of the message's, so emptying the text
/// sent an edit Discord refuses, and took a place from the files added.
#[test]
fn a_links_picture_is_no_file_of_an_edited_message() {
    let mut app = discord_channel();
    let pictures = vec![
        crate::chat::Attachment {
            name: "link.png".into(),
            ..Default::default()
        };
        crate::chat::MAX_FILES
    ];
    let mut own = message("d:6", true);
    own.attachments = pictures;
    app.state.messages = Arc::new(timeline(vec![own]));

    let file = std::env::temp_dir().join(format!("backcord-link-edit-{}.txt", std::process::id()));
    std::fs::write(&file, "more").unwrap();
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::AddEditFiles(vec![file.clone()]));
    let _ = std::fs::remove_file(file);
    assert_eq!(app.state.edit().expect("editing").added.len(), 1);
    app.dispatch(Action::RemoveEditAdded(0));

    app.dispatch(Action::SetEditText(String::new()));
    assert!(app.dispatch(Action::SaveEdit).is_empty(), "nothing is sent");
    assert_eq!(app.state.confirm_delete.as_deref(), Some("d:6"));
}

/// A sticker isn't among a message's own files, so emptying the text beside
/// one asked to delete the message, sticker and all.
#[test]
fn emptying_the_text_beside_a_sticker_keeps_the_message() {
    let mut app = discord_channel();
    let mut own = message("d:6", true);
    own.attachments = vec![crate::chat::Attachment {
        name: "Wave".into(),
        placement: crate::chat::Placement::Sticker,
        ..Default::default()
    }];
    app.state.messages = Arc::new(timeline(vec![own]));
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::SetEditText(String::new()));
    assert!(matches!(
        app.dispatch(Action::SaveEdit).as_slice(),
        [Effect::Backend(Command::Edit { item, body, .. })] if item == "d:6" && body.is_empty()
    ));
    assert!(app.state.confirm_delete.is_none());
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
    assert_eq!(
        app.state.scheduled.list.len(),
        1,
        "kept until Discord takes it"
    );
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "good evening".into(),
        result: Ok(()),
    });
    assert_eq!(app.state.scheduled.list.len(), 1, "Discord hasn't said yet");
    app.apply(Event::SendEnded {
        report: options.report.expect("it asks how it ends"),
        sent: true,
        unsure: false,
    });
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
            wired: None,
            silent: false,
            due_ms: 1,
            maybe_sent: false,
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
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "eight".into(),
        result: Ok(()),
    });
    app.apply(Event::SendEnded {
        report: 8,
        sent: true,
        unsure: false,
    });
    assert!(app.state.scheduled.list.is_empty() && app.state.scheduled.missed.is_empty());

    // Scheduled to notify, it does with the Silent Message Toggle lit.
    app.state.sending = None;
    app.state.silent_send = true;
    app.state.scheduled.list.push(ScheduledMessage {
        id: 9,
        room: "discord:10:11".into(),
        place: "general".into(),
        text: "nine".into(),
        wired: None,
        silent: false,
        due_ms: 1,
        maybe_sent: false,
    });
    let Command::Send { options, .. } =
        send_command(app.dispatch(Action::Schedule(ScheduleAction::Due)))
    else {
        unreachable!()
    };
    assert!(!options.silent);
    assert!(app.state.silent_send, "the toggle stays lit");
}

/// One Discord refused kept its row in the channel once it was given another
/// time or removed, and Retry there sent it all the same, or twice.
#[test]
fn a_refused_scheduled_message_leaves_no_row_to_retry() {
    let refused = || {
        let mut app = discord_channel();
        app.state.scheduled.list.push(ScheduledMessage {
            id: 7,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: "seven".into(),
            wired: None,
            silent: false,
            due_ms: 1,
            maybe_sent: false,
        });
        app.state.scheduled.missed.push(7);
        app.state.unsent = Arc::new(vec![chat::UnsentMessage {
            room: "discord:10:11".into(),
            item: "d:pending".into(),
            body: "seven".into(),
            delivery: chat::Delivery::Failed,
            kept: false,
            editable: true,
            report: Some(7),
        }]);
        app
    };
    let cancels = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Cancel { item, .. }) if item == "d:pending")
        })
    };
    let mut app = refused();
    assert!(cancels(
        &app.dispatch(Action::Schedule(ScheduleAction::Remove(7)))
    ));
    let mut app = refused();
    app.dispatch(Action::Schedule(ScheduleAction::Edit(7)));
    app.dispatch(Action::Schedule(ScheduleAction::In(30)));
    assert!(cancels(
        &app.dispatch(Action::Schedule(ScheduleAction::Set))
    ));
    assert_eq!(app.state.scheduled.list.len(), 1);
}

/// Scheduled as silent, a text that began with @silent already was posted
/// with it.
#[test]
fn a_silent_scheduled_message_says_silent_once() {
    for (text, said) in [("@silent hi", "hi"), ("@silently hi", "@silently hi")] {
        let mut app = discord_channel();
        app.state.scheduled.list.push(ScheduledMessage {
            id: 7,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: text.into(),
            wired: None,
            silent: true,
            due_ms: 1,
            maybe_sent: false,
        });
        let Command::Send { body, options, .. } =
            send_command(app.dispatch(Action::Schedule(ScheduleAction::Due)))
        else {
            unreachable!()
        };
        assert_eq!(body, said);
        assert!(options.silent);
    }
}

/// In the hour that comes twice as summer time ends, a delay was refused as
/// gone by, and one due in the second hour moved to the first as only its
/// text changed: the day and the time read the same in both.
#[test]
fn a_scheduled_message_keeps_its_moment_until_its_time_is_typed_over() {
    let mut app = discord_channel();
    app.dispatch(Action::SetDraft("good morning".into()));
    app.dispatch(Action::Schedule(ScheduleAction::Open));
    app.dispatch(Action::Schedule(ScheduleAction::In(30)));
    let dialog = app.state.scheduled.dialog.as_mut().expect("the dialog");
    let at = dialog.at.expect("the moment");
    // The same day and time an hour on, as where the hour comes twice.
    dialog.at = Some(at + 3_600_000);
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    let waiting = app.state.scheduled.list[0].clone();
    assert_eq!(waiting.due_ms, at + 3_600_000);
    app.dispatch(Action::Schedule(ScheduleAction::Edit(waiting.id)));
    app.dispatch(Action::Schedule(ScheduleAction::Text("hello".into())));
    let dialog = app.state.scheduled.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.at, Some(waiting.due_ms));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert_eq!(app.state.scheduled.list[0].due_ms, waiting.due_ms);
    app.dispatch(Action::Schedule(ScheduleAction::Edit(waiting.id)));
    app.dispatch(Action::Schedule(ScheduleAction::Time("09:00".into())));
    let dialog = app.state.scheduled.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.at, None, "what's typed counts");
}

#[test]
fn a_scheduled_message_keeps_whom_it_mentions_from_another_room() {
    let mut app = discord_channel();
    app.state.members = Some(Ok(Arc::new(vec![member("2", "Ann")])));
    app.dispatch(Action::SetDraft("hi @Ann".into()));
    app.dispatch(Action::Schedule(ScheduleAction::Open));
    app.dispatch(Action::Schedule(ScheduleAction::In(30)));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    let waiting = app.state.scheduled.list[0].clone();
    assert_eq!(waiting.text, "hi @Ann", "listed and edited as typed");
    assert_eq!(waiting.wired.as_deref(), Some("hi <@2>"));
    // Another room shows as it comes due, and as only its time changes.
    app.state.busy = false;
    app.state.selected = None;
    app.state.members = None;
    app.dispatch(Action::Schedule(ScheduleAction::Edit(waiting.id)));
    app.dispatch(Action::Schedule(ScheduleAction::In(60)));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    app.state.scheduled.list[0].due_ms = 0;
    let effects = app.dispatch(Action::Schedule(ScheduleAction::Due));
    let sent = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Send { body, .. }) => Some(body.as_str()),
        _ => None,
    });
    assert_eq!(sent, Some("hi <@2>"));
}

#[test]
fn a_scheduled_message_goes_unopened_and_one_refused_waits_among_the_missed() {
    let mut app = discord_channel();
    app.state.busy = false;
    // Another room shows: it goes all the same, straight to Discord.
    app.state.selected = None;
    app.state.scheduled.list.push(ScheduledMessage {
        id: 3,
        room: "discord:10:11".into(),
        place: "general".into(),
        text: "three".into(),
        wired: None,
        silent: false,
        due_ms: 1,
        maybe_sent: false,
    });
    let effects = app.dispatch(Action::Schedule(ScheduleAction::Due));
    let sent = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Send { room, body, .. }) => Some((room.as_str(), body.as_str())),
        _ => None,
    });
    assert_eq!(sent, Some(("discord:10:11", "three")));
    assert_eq!(app.state.scheduled.list.len(), 1, "kept until taken");
    assert!(
        app.dispatch(Action::Schedule(ScheduleAction::Due))
            .is_empty(),
        "not twice"
    );
    // Saving an edit of it now would queue it again.
    app.dispatch(Action::Schedule(ScheduleAction::Edit(3)));
    app.dispatch(Action::Schedule(ScheduleAction::In(30)));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert_eq!(
        app.state
            .scheduled
            .dialog
            .as_ref()
            .and_then(|dialog| dialog.error),
        Some("This message has already been sent.")
    );
    app.dispatch(Action::Schedule(ScheduleAction::Close));
    // Refused, it waits among those missed rather than being lost.
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "three".into(),
        result: Err("Discord refused it"),
    });
    assert_eq!(app.state.scheduled.list.len(), 1);
    assert_eq!(app.state.scheduled.missed, [3]);
    assert!(app.state.scheduled.asking);
    // Taken by the backend, then refused by Discord, it isn't lost either.
    app.dispatch(Action::Schedule(ScheduleAction::SendMissed(None)));
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "three".into(),
        result: Ok(()),
    });
    assert!(
        app.state.sending.is_none(),
        "the composer is free meanwhile"
    );
    assert!(
        app.dispatch(Action::Schedule(ScheduleAction::Due))
            .is_empty(),
        "not twice while Discord answers"
    );
    app.apply(Event::SendEnded {
        report: 3,
        sent: false,
        unsure: false,
    });
    assert_eq!(app.state.scheduled.list.len(), 1);
    assert_eq!(app.state.scheduled.missed, [3]);
    assert!(
        !app.state.scheduled.list[0].maybe_sent,
        "Discord refused it"
    );
    // On its way, a crash would leave it as one Discord may have.
    app.dispatch(Action::Schedule(ScheduleAction::SendMissed(None)));
    assert!(app.state.scheduled.list[0].maybe_sent);
    // One with no answer waits, and says so before it's sent again.
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "three".into(),
        result: Ok(()),
    });
    app.apply(Event::SendEnded {
        report: 3,
        sent: false,
        unsure: true,
    });
    assert_eq!(app.state.scheduled.missed, [3]);
    assert!(app.state.scheduled.list[0].maybe_sent);
    assert!(
        app.dispatch(Action::Schedule(ScheduleAction::Due))
            .is_empty(),
        "never again by itself"
    );
    // Refused the second time, the first may still be there.
    app.dispatch(Action::Schedule(ScheduleAction::SendMissed(None)));
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "three".into(),
        result: Err("Discord refused it"),
    });
    assert!(app.state.scheduled.list[0].maybe_sent);
}

fn unsent(item: &str, delivery: chat::Delivery, report: Option<u64>) -> Event {
    Event::Unsent(Arc::new(vec![chat::UnsentMessage {
        room: "discord:10:11".into(),
        item: item.into(),
        body: "three".into(),
        delivery,
        kept: false,
        editable: report.is_none(),
        report,
    }]))
}

/// Cancel of a scheduled message already handed over takes it back there
/// while it waits, and says so when it's too late.
#[test]
fn a_scheduled_message_that_waits_to_go_can_still_be_cancelled() {
    let mut app = discord_channel();
    app.state.busy = false;
    app.state.scheduled.list.push(ScheduledMessage {
        id: 3,
        room: "discord:10:11".into(),
        place: "general".into(),
        text: "three".into(),
        wired: None,
        silent: false,
        due_ms: 1,
        maybe_sent: false,
    });
    app.dispatch(Action::Schedule(ScheduleAction::Due));
    app.apply(Event::SendResult {
        room: "discord:10:11".into(),
        body: "three".into(),
        result: Ok(()),
    });
    app.apply(unsent("n:1", chat::Delivery::Sending, Some(3)));
    app.dispatch(Action::Schedule(ScheduleAction::Remove(3)));
    assert_eq!(app.state.scheduled.list.len(), 1, "it's on its way");
    assert!(app.state.notice.is_some());
    app.apply(unsent("n:1", chat::Delivery::Waiting, Some(3)));
    let effects = app.dispatch(Action::Schedule(ScheduleAction::Remove(3)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Cancel { item, .. }) if item == "n:1"
    )));
    assert!(app.state.scheduled.list.is_empty());
}

/// Edit on a message that didn't go puts it back in the composer, before
/// what's written there, and cancels it.
#[test]
fn a_message_that_didnt_go_can_be_taken_back() {
    let mut app = discord_channel();
    app.state.busy = false;
    let mut messages = app.state.messages.to_vec();
    messages.push(Arc::new(chat::ChatMessage {
        item: "n:1".into(),
        body: "a tpyo".into(),
        delivery: chat::Delivery::Failed,
        own: true,
        ..Default::default()
    }));
    app.state.messages = Arc::new(messages);
    app.dispatch(Action::SetDraft("later".into()));
    app.dispatch(Action::TakeBack("n:1".into()));
    assert_eq!(app.state.draft(), "later", "nothing says it may");
    app.apply(unsent("n:1", chat::Delivery::Failed, None));
    let effects = app.dispatch(Action::TakeBack("n:1".into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Cancel { item, .. }) if item == "n:1"
    )));
    assert_eq!(app.state.draft(), "a tpyo\nlater");
}

/// Message Burst makes a scheduled message an edit of the last one: it
/// leaves the queue once Discord saved the edit, and waits among those
/// missed, the edit closed, if it didn't.
#[test]
fn a_scheduled_message_burst_joins_leaves_the_queue_once() {
    for (saved, why) in [
        (true, ""),
        (false, "Discord refused it"),
        (false, chat::STOPPED_UNANSWERED),
    ] {
        let mut app = discord_channel();
        let room = "discord:10:11".to_owned();
        app.state.scheduled.list.push(ScheduledMessage {
            id: 4,
            room: room.clone(),
            place: "general".into(),
            text: "four".into(),
            wired: None,
            silent: false,
            due_ms: 1,
            maybe_sent: false,
        });
        app.burst_from = Some((room.clone(), std::time::Instant::now()));
        plus(crate::compose_plus::Config {
            burst_secs: 60,
            ..Default::default()
        });
        let effects = app.dispatch(Action::Schedule(ScheduleAction::Due));
        plus(Default::default());
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Edit { item, .. }) if item == "d:6"
        )));
        app.apply(Event::EditResult {
            room,
            item: "d:6".into(),
            result: if saved { Ok(()) } else { Err(why.into()) },
        });
        assert!(app.state.edit().is_none());
        assert_eq!(app.state.scheduled.list.is_empty(), saved);
        if let [missed] = app.state.scheduled.list.as_slice() {
            // Refused, it surely didn't go.
            assert_eq!(missed.maybe_sent, chat::may_have_gone(why), "{why}");
        }
        assert_eq!(app.state.scheduled.missed.is_empty(), saved);
        assert!(
            app.dispatch(Action::Schedule(ScheduleAction::Due))
                .is_empty(),
            "it doesn't go again by itself"
        );
    }
}

/// Silent Edit on Discord: the old message is the backend's to delete, once
/// Discord took the new one, and the files added go with it. Its field
/// closes as the backend takes it, and stays when it doesn't.
#[test]
fn a_silent_edit_deletes_the_old_message_only_once_the_new_one_is_there() {
    let mut app = discord_channel();
    app.state.messages = Arc::new(timeline(vec![message("d:7", true)]));
    let folder = tempfile::tempdir().unwrap();
    let added = folder.path().join("added.txt");
    std::fs::write(&added, "more").unwrap();
    app.dispatch(Action::SilentEdit("d:7".into()));
    app.dispatch(Action::SetEditText("Better words".into()));
    app.dispatch(Action::AddEditFiles(vec![added]));
    let save = |app: &mut Application| {
        let effects = app.dispatch(Action::SaveEdit);
        let [Effect::Backend(Command::Send { options, files, .. })] = effects.as_slice() else {
            panic!("a send alone, got {} effects", effects.len());
        };
        assert!(options.silent);
        assert_eq!((options.replaces, files.len()), (Some(7), 1));
    };
    save(&mut app);
    let answer = |result| Event::SendResult {
        room: "discord:10:11".into(),
        body: "Better words".into(),
        result,
    };
    app.apply(answer(Err("refused")));
    assert!(app.state.edit().is_some(), "to try again");
    save(&mut app);
    app.apply(answer(Ok(())));
    assert!(app.state.edit().is_none());
}

/// Composer plug-ins (`crate::compose_plus`) set for one test.
fn plus(config: crate::compose_plus::Config) {
    crate::compose_plus::set(config);
}

#[test]
fn custom_commands_word_guard_and_signature_change_what_goes() {
    let mut app = discord_channel();
    plus(crate::compose_plus::Config {
        commands: crate::compose_plus::parse_commands("hi = Hello all"),
        guard_words: crate::compose_plus::parse_words("darn"),
        signature: "- A".into(),
        ..Default::default()
    });
    app.dispatch(Action::SetDraft("/hi darn it".into()));
    let Command::Send { body, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "Hello all \\*\\*\\*\\* it\n- A");
    app.state.sending = None;
    plus(crate::compose_plus::Config {
        guard_words: vec!["darn".into()],
        guard_blocks: true,
        ..Default::default()
    });
    app.dispatch(Action::SetDraft("darn".into()));
    assert!(
        app.dispatch(Action::Send).is_empty(),
        "Word Guard blocks it"
    );
    assert!(app.state.notice.is_some());
    plus(Default::default());
}

#[test]
fn plus_reacts_and_sed_edit_act_on_messages_there() {
    let mut app = discord_channel();
    plus(crate::compose_plus::Config {
        plus_reacts: true,
        sed: true,
        ..Default::default()
    });
    app.dispatch(Action::SetDraft("++👍".into()));
    let effects = app.dispatch(Action::Send);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Send { .. }))),
        "a reaction, not a message"
    );
    assert_eq!(app.state.draft(), "", "the draft goes");
    app.dispatch(Action::SetDraft("s/Body/Text/".into()));
    let effects = app.dispatch(Action::Send);
    let edited = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Edit { item, body, .. }) => Some((item.clone(), body.clone())),
        _ => None,
    });
    assert_eq!(edited, Some(("d:6".into(), "Text of d:6".into())));
    assert_eq!(app.state.draft(), "");
    plus(Default::default());
}

#[test]
fn message_burst_joins_the_last_and_repeat_sends_again() {
    let mut app = discord_channel();
    plus(crate::compose_plus::Config {
        burst_secs: 60,
        ..Default::default()
    });
    app.dispatch(Action::SetDraft("first".into()));
    send_command(app.dispatch(Action::Send));
    app.state.sending = None;
    app.dispatch(Action::SetDraft("more".into()));
    let effects = app.dispatch(Action::Send);
    let edited = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Edit { body, .. }) => Some(body.clone()),
        _ => None,
    });
    assert_eq!(edited.as_deref(), Some("Body of d:6\nmore"));
    app.state.sending = None;
    plus(Default::default());
    app.dispatch(Action::SetDraft("kept".into()));
    let Command::Send { body, reply, .. } = send_command(app.dispatch(Action::RepeatMessage {
        item: "d:5".into(),
        reply: true,
    })) else {
        unreachable!()
    };
    assert_eq!(body, "Body of d:5");
    assert_eq!(reply.as_deref(), Some("d:5"));
    assert_eq!(app.state.draft(), "kept", "the composer keeps its text");
    assert!(app.state.compose().is_none());
}

#[test]
fn what_goes_beside_the_composer_leaves_its_reply_once_sent() {
    let mut app = discord_channel();
    let room = app.state.rooms[0].id.clone();
    app.dispatch(Action::Reply("d:5".into()));
    send_command(app.dispatch(Action::RepeatMessage {
        item: "d:6".into(),
        reply: false,
    }));
    app.apply(Event::SendResult {
        room,
        body: "Body of d:6".into(),
        result: Ok(()),
    });
    assert!(matches!(app.state.compose(), Some(Compose::Reply { .. })));
}

/// Custom Menu's Send leaves the files waiting and the reply open to the
/// composer.
#[test]
fn text_sent_beside_takes_neither_the_files_nor_the_reply() {
    let mut app = discord_channel();
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "notes").unwrap();
    app.dispatch(Action::SetDraft("kept".into()));
    app.dispatch(Action::Reply("d:5".into()));
    app.dispatch(Action::Stage(vec![notes]));
    assert_eq!(app.state.staged().len(), 1);
    let Command::Send {
        body, reply, files, ..
    } = send_command(app.dispatch(Action::SendBeside {
        text: "on its own".into(),
        reply: None,
    }))
    else {
        unreachable!()
    };
    assert_eq!(body, "on its own");
    assert_eq!(reply, None);
    assert!(files.is_empty());
    assert_eq!(app.state.draft(), "kept");
    assert_eq!(app.state.staged().len(), 1);
    assert!(matches!(app.state.compose(), Some(Compose::Reply { .. })));
}

/// Refused, what joined the last message was in an edit no field showed, and
/// the composer empty.
#[test]
fn what_message_burst_or_sed_edit_joined_comes_back_refused() {
    let mut app = discord_channel();
    let room = app.state.rooms[0].id.clone();
    plus(crate::compose_plus::Config {
        burst_secs: 60,
        sed: true,
        ..Default::default()
    });
    for (typed, since, back) in [
        ("more", "", "more"),
        ("more", "and then", "more\nand then"),
        ("s/Body/Text/", "", "s/Body/Text/"),
    ] {
        app.burst_from = Some((room.clone(), std::time::Instant::now()));
        app.dispatch(Action::SetDraft(typed.into()));
        let effects = app.dispatch(Action::Send);
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Edit { item, .. }) if item == "d:6"
        )));
        assert!(app.state.edit().is_none(), "no field shows it");
        assert_eq!(app.state.draft(), "");
        app.dispatch(Action::SetDraft(since.into()));
        let kept = app.apply(Event::EditResult {
            room: room.clone(),
            item: "d:6".into(),
            result: Err("no".into()),
        });
        assert_eq!(app.state.draft(), back);
        assert!(kept.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::SaveDraft { body, .. }) if body == back
        )));
    }
    plus(Default::default());
}

/// Its last message's edit closed before Discord answered it, a message sent
/// then would have joined it by an edit that doesn't go, and been lost.
#[test]
fn message_burst_leaves_a_message_whose_edit_is_on_its_way() {
    let mut app = discord_channel();
    plus(crate::compose_plus::Config {
        burst_secs: 60,
        ..Default::default()
    });
    app.burst_from = Some((app.state.rooms[0].id.clone(), std::time::Instant::now()));
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::SetEditText("changed".into()));
    assert!(!app.dispatch(Action::SaveEdit).is_empty());
    app.dispatch(Action::CancelEdit);
    app.dispatch(Action::SetDraft("more".into()));
    let Command::Send { body, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "more");
    plus(Default::default());
}

#[test]
fn message_burst_and_sed_edit_leave_an_edit_open_as_it_is() {
    let mut app = discord_channel();
    plus(crate::compose_plus::Config {
        burst_secs: 60,
        sed: true,
        ..Default::default()
    });
    app.dispatch(Action::SetDraft("first".into()));
    send_command(app.dispatch(Action::Send));
    app.state.sending = None;
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::SetEditText("half written".into()));
    app.dispatch(Action::SetDraft("more".into()));
    send_command(app.dispatch(Action::Send));
    app.state.sending = None;
    assert_eq!(app.state.edit().unwrap().text, "half written");
    app.dispatch(Action::SetDraft("s/Text/Body/".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    assert_eq!(app.state.edit().unwrap().text, "half written");
    assert_eq!(app.state.draft(), "s/Text/Body/");
    plus(Default::default());
}
