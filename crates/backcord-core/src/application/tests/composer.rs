//! The composer: drafts, replies, edits and files.

use super::*;

#[test]
fn failed_sends_keep_the_draft_and_newer_drafts_survive_confirmation() {
    let mut app = connected();
    assert!(matches!(
        app.dispatch(Action::SetDraft("First".into())).as_slice(),
        [
            Effect::Backend(Command::Typing { room: typing, typing: true }),
            Effect::Backend(Command::SaveDraft { room, body }),
        ] if typing == "dm" && room == "dm" && body == "First"
    ));
    assert!(app.dispatch(Action::SetDraft("First".into())).is_empty());
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { reply: None, .. }
    ));
    assert!(app.dispatch(Action::Send).is_empty(), "one send at a time");
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "First".into(),
        result: Err("offline"),
    });
    assert_eq!(app.state.draft(), "First");
    assert_eq!(app.state.notice.as_deref(), Some("offline"));
    send_command(app.dispatch(Action::Send));
    app.dispatch(Action::SetDraft("Next message".into()));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "First".into(),
        result: Ok(()),
    });
    assert_eq!(app.state.draft(), "Next message");
    assert!(app.state.sending.is_none());
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SetDraft("Other room draft".into()));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Next message".into(),
        result: Ok(()),
    });
    assert_eq!(app.state.draft(), "Other room draft");
}

#[test]
fn up_in_an_empty_composer_edits_the_newest_own_message() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![
            message("e:$old", true),
            message("e:$mine", true),
            message("e:$bob", false),
        ]),
    });
    app.dispatch(Action::EditLast);
    let editing = app.state.edit().expect("editing");
    assert_eq!(editing.item, "e:$mine");
    assert_eq!(editing.text, "Body of e:$mine");
    assert_eq!(app.state.draft(), "", "the composer is left alone");
}

/// Up in the empty composer threw away what another edit had typed.
#[test]
fn up_in_an_empty_composer_keeps_an_edit_under_way() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$old", true), message("e:$mine", true)]),
    });
    app.dispatch(Action::Edit("e:$old".into()));
    app.dispatch(Action::SetEditText("half written".into()));
    app.dispatch(Action::EditLast);
    let editing = app.state.edit().expect("editing");
    assert_eq!(editing.item, "e:$old");
    assert_eq!(editing.text, "half written");
    // With nothing changed, it goes to the newest, as before.
    app.dispatch(Action::SetEditText("Body of e:$old".into()));
    app.dispatch(Action::EditLast);
    assert_eq!(app.state.edit().expect("editing").item, "e:$mine");
}

#[test]
fn a_reply_mentions_its_author_unless_switched_off() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    app.dispatch(Action::ReplyPing(true));
    app.dispatch(Action::Reply("e:$bob".into()));
    assert!(matches!(
        app.state.compose(),
        Some(Compose::Reply { ping: true, .. })
    ));
    app.dispatch(Action::ToggleReplyPing { aside: false });
    app.dispatch(Action::SetDraft("@silent hi".into()));
    let Command::Send { body, options, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "@silent hi", "Matrix has no silent messages");
    assert_eq!(
        options,
        crate::chat::SendOptions {
            quiet_reply: true,
            silent: false,
            tts: false,
            not_before: None,
            report: None,
            replaces: None,
            gif: false,
        }
    );
}

#[test]
fn a_message_held_for_a_slowmode_goes_with_when_it_may() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    let until = std::time::SystemTime::now() + std::time::Duration::from_secs(40);
    app.dispatch(Action::SetDraft("later".into()));
    let Command::Send { options, .. } = send_command(app.dispatch(Action::SendHeld(until))) else {
        unreachable!()
    };
    assert_eq!(options.not_before, Some(until));
    // A message sent as usual, in a composer not sending one, doesn't wait.
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    app.dispatch(Action::SetDraft("now".into()));
    let Command::Send { options, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(options.not_before, None, "only the held message waits");
}

#[test]
fn a_draft_changed_in_another_window_follows_unless_changed_here_too() {
    let mut app = connected();
    let elsewhere = |app: &mut Application, was: &str, body: &str| {
        app.apply(Event::DraftElsewhere {
            room: "dm".into(),
            was: was.into(),
            body: body.into(),
        });
    };
    app.apply(Event::Draft {
        room: "dm".into(),
        body: "Hi".into(),
    });
    elsewhere(&mut app, "Hi", "Hi there");
    assert_eq!(app.state.draft(), "Hi there");
    app.dispatch(Action::SetDraft("Typed here".into()));
    elsewhere(&mut app, "Hi there", "");
    assert_eq!(app.state.draft(), "Typed here");
    elsewhere(&mut app, "Typed here", "");
    assert_eq!(app.state.draft(), "", "sent there");
}

#[test]
fn replies_and_saved_drafts_share_one_composer() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false), message("e:$mine", true)]),
    });
    app.apply(Event::Draft {
        room: "dm".into(),
        body: "Saved earlier".into(),
    });
    assert_eq!(app.state.draft(), "Saved earlier");
    app.dispatch(Action::SetDraft("Typed now".into()));
    app.apply(Event::Draft {
        room: "dm".into(),
        body: "Stale".into(),
    });
    assert_eq!(app.state.draft(), "Typed now");

    assert!(app.dispatch(Action::Edit("e:$bob".into())).is_empty());
    assert!(app.state.edit().is_none(), "only own messages are editable");
    app.dispatch(Action::Reply("e:$bob".into()));
    assert!(matches!(app.state.compose(), Some(Compose::Reply { author, .. }) if author == "Bob"));
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { reply: Some(item), body, .. } if item == "e:$bob" && body == "Typed now"
    ));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Typed now".into(),
        result: Ok(()),
    });
    assert!(app.state.compose().is_none() && app.state.draft().is_empty());
}

#[test]
fn a_reply_leaves_the_composer_as_its_message_goes_and_comes_back_if_not_sent() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false)]),
    });
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::SetDraft("Answer".into()));
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { reply: Some(item), .. } if item == "e:$bob"
    ));
    // Gone at once, as the message goes, and the next is a reply only if
    // chosen again.
    assert!(app.state.compose().is_none());
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Answer".into(),
        result: Ok(()),
    });
    assert!(app.state.compose().is_none());
    app.dispatch(Action::SetDraft("Next".into()));
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { reply: None, .. }
    ));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Next".into(),
        result: Ok(()),
    });
    // A message that couldn't go gives its reply back, to try again.
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::SetDraft("Lost".into()));
    let _ = send_command(app.dispatch(Action::Send));
    assert!(app.state.compose().is_none());
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Lost".into(),
        result: Err("offline"),
    });
    assert!(matches!(app.state.compose(), Some(Compose::Reply { item, .. }) if item == "e:$bob"));
}

/// A room with a message of Bob's and one of this account's. An open edit is
/// its own field, as in Discord's inline editor, so the composer keeps its
/// draft and its reply.
fn editing_app() -> Application {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false), message("e:$mine", true)]),
    });
    app
}

fn edit_command(effects: Vec<Effect>) -> (String, String) {
    match effects.as_slice() {
        [Effect::Backend(Command::Edit { item, body, .. })] => (item.clone(), body.clone()),
        other => panic!("expected one edit command, got {} effects", other.len()),
    }
}

/// An edit takes the message's own files off, as Discord's X on each does,
/// and puts one back; never the last while the text is empty.
#[test]
fn an_edit_takes_files_off_the_message() {
    let file = |name: &str| chat::Attachment {
        name: name.into(),
        size: None,
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video: false,
        url: None,
        description: None,
        ..Default::default()
    };
    let mut mine = message("e:$mine", true);
    // Two files of its own, then a linked picture, which isn't one.
    mine.attachments = vec![file("a.txt"), file("b.txt"), file("link.png")];
    mine.own_files = 2;
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![mine]),
    });
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::ToggleEditFile(2));
    assert!(app.state.edit().unwrap().removed.is_empty(), "not its own");
    app.dispatch(Action::ToggleEditFile(0));
    app.dispatch(Action::ToggleEditFile(1));
    app.dispatch(Action::ToggleEditFile(1));
    assert_eq!(app.state.edit().unwrap().removed, [0]);
    // The text unchanged, taking a file off still saves.
    match app.dispatch(Action::SaveEdit).as_slice() {
        [Effect::Backend(Command::Edit { item, removed, .. })] => {
            assert_eq!((item.as_str(), removed.as_slice()), ("e:$mine", &[0][..]));
        }
        other => panic!("expected one edit, got {} effects", other.len()),
    }
    // With no text, the last file stays.
    app.apply(Event::EditResult {
        room: "dm".into(),
        item: "e:$mine".into(),
        result: Ok(()),
    });
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText(String::new()));
    app.dispatch(Action::ToggleEditFile(0));
    app.dispatch(Action::ToggleEditFile(1));
    assert_eq!(app.state.edit().unwrap().removed, [0]);
}

#[test]
fn an_edit_is_its_own_field_and_leaves_the_composer_alone() {
    let mut app = editing_app();
    app.dispatch(Action::SetDraft("Unsent".into()));
    app.dispatch(Action::Edit("e:$mine".into()));
    let editing = app.state.edit().expect("editing");
    assert_eq!(
        (editing.item.as_str(), editing.text.as_str()),
        ("e:$mine", "Body of e:$mine")
    );
    assert_eq!(app.state.draft(), "Unsent", "the composer keeps its draft");
    // Typing in either field goes to that field alone.
    assert!(
        app.dispatch(Action::SetEditText("Corrected".into()))
            .is_empty(),
        "an edit's text is not saved as a draft"
    );
    assert!(
        !app.dispatch(Action::SetDraft("Unsent too".into()))
            .is_empty()
    );
    assert_eq!(app.state.edit().unwrap().text, "Corrected");
    assert_eq!(app.state.draft(), "Unsent too");
    // Saving sends the edit's text and keeps it open until Discord has it.
    assert_eq!(
        edit_command(app.dispatch(Action::SaveEdit)),
        ("e:$mine".into(), "Corrected".into())
    );
    app.apply(Event::EditResult {
        room: "dm".into(),
        item: "e:$mine".into(),
        result: Err("refused".into()),
    });
    assert_eq!(app.state.edit().expect("still open").text, "Corrected");
    assert_eq!(app.state.draft(), "Unsent too");
    app.dispatch(Action::SaveEdit);
    app.apply(Event::EditResult {
        room: "dm".into(),
        item: "e:$mine".into(),
        result: Ok(()),
    });
    assert!(app.state.edit().is_none());
    assert_eq!(app.state.draft(), "Unsent too", "the draft is still there");
}

/// An edit waiting for Discord's answer, as one whose files go or on a slow
/// connection, held every message: Enter sent nothing, and said nothing,
/// until the answer came.
#[test]
fn a_message_goes_while_an_edit_waits_for_its_answer() {
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText("Corrected".into()));
    assert!(!app.dispatch(Action::SaveEdit).is_empty());
    assert!(
        app.dispatch(Action::SaveEdit).is_empty(),
        "the same edit isn't saved twice"
    );
    app.dispatch(Action::SetDraft("Next".into()));
    assert!(app.state.can_send());
    let sent = app.dispatch(Action::Send);
    assert!(sent.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Send { body, .. }) if body == "Next"
    )));
    // The edit's answer says nothing of the message, nor the other way.
    app.apply(Event::EditResult {
        room: "dm".into(),
        item: "e:$mine".into(),
        result: Ok(()),
    });
    assert!(app.state.edit().is_none() && app.state.saving.is_empty());
    assert_eq!(app.state.sending.as_deref(), Some("dm"));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "Next".into(),
        result: Ok(()),
    });
    assert!(app.state.sending.is_none() && app.state.draft().is_empty());
}

/// Written on while Discord took the edit as it was, the field closed with
/// what was added.
#[test]
fn an_edit_written_on_while_its_saved_stays_open() {
    let mut app = editing_app();
    let took = || Event::EditResult {
        room: "dm".into(),
        item: "e:$mine".into(),
        result: Ok(()),
    };
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText("Corrected".into()));
    app.dispatch(Action::SaveEdit);
    app.dispatch(Action::SetEditText("Corrected again".into()));
    app.apply(took());
    assert_eq!(app.state.edit().expect("open").text, "Corrected again");
    assert_eq!(
        edit_command(app.dispatch(Action::SaveEdit)),
        ("e:$mine".into(), "Corrected again".into())
    );
    app.apply(took());
    assert!(app.state.edit().is_none());
}

#[test]
fn cancelling_an_edit_drops_its_text_and_keeps_the_draft() {
    let mut app = editing_app();
    app.dispatch(Action::SetDraft("Unsent".into()));
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText("Never saved".into()));
    assert!(app.dispatch(Action::CancelEdit).is_empty());
    assert!(app.state.edit().is_none());
    assert_eq!(app.state.draft(), "Unsent");
    // Editing again starts from the message, not from what was dropped.
    app.dispatch(Action::Edit("e:$mine".into()));
    assert_eq!(app.state.edit().unwrap().text, "Body of e:$mine");
}

#[test]
fn a_reply_and_an_edit_are_open_together() {
    let mut app = editing_app();
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::Edit("e:$mine".into()));
    assert!(matches!(app.state.compose(), Some(Compose::Reply { .. })));
    assert!(app.state.edit().is_some());
    app.dispatch(Action::CancelCompose);
    assert!(app.state.compose().is_none(), "cancelling the reply");
    assert!(app.state.edit().is_some(), "leaves the edit open");
    app.dispatch(Action::Reply("e:$bob".into()));
    app.dispatch(Action::SetDraft("Hi".into()));
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { reply: Some(item), body, .. } if item == "e:$bob" && body == "Hi"
    ));
    assert!(app.state.edit().is_some(), "sending doesn't touch the edit");
}

#[test]
fn only_one_message_is_edited_at_a_time_in_a_room() {
    let mut app = editing_app();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$one", true), message("e:$two", true)]),
    });
    app.dispatch(Action::Edit("e:$one".into()));
    app.dispatch(Action::SetEditText("half".into()));
    app.dispatch(Action::Edit("e:$two".into()));
    let editing = app.state.edit().unwrap();
    assert_eq!(
        (editing.item.as_str(), editing.text.as_str()),
        ("e:$two", "Body of e:$two")
    );
}

/// Discord refuses an edit past its limit, as it does a message: it's told
/// before it's sent. One longer already may still be made shorter.
#[cfg(feature = "discord")]
#[test]
fn an_edit_too_long_for_discord_stays_open() {
    let (mut app, room) = super::slash_commands::in_discord_channel();
    let mut long = message("d:6", true);
    long.body = "b".repeat(3000);
    app.apply(Event::Timeline {
        room,
        messages: timeline(vec![message("d:5", true), long]),
    });
    app.dispatch(Action::Edit("d:5".into()));
    app.dispatch(Action::SetEditText("a".repeat(2001)));
    assert!(app.dispatch(Action::SaveEdit).is_empty(), "nothing is sent");
    assert_eq!(app.state.edit().unwrap().text.len(), 2001);
    assert!(app.state.sending.is_none());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Discord messages are at most 2000 characters.")
    );
    app.dispatch(Action::CancelEdit);
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::SetEditText("b".repeat(2500)));
    assert_eq!(edit_command(app.dispatch(Action::SaveEdit)).1.len(), 2500);
}

#[test]
fn saving_an_edit_that_changed_nothing_just_closes_it() {
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    assert!(app.dispatch(Action::SaveEdit).is_empty(), "nothing is sent");
    assert!(app.state.edit().is_none());
}

#[test]
fn saving_an_empty_edit_asks_whether_to_delete_the_message() {
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText("  \n".into()));
    assert!(app.dispatch(Action::SaveEdit).is_empty(), "nothing is sent");
    assert_eq!(app.state.confirm_delete.as_deref(), Some("e:$mine"));
    assert!(
        app.state.edit().is_some(),
        "the edit stays open behind the question"
    );
    // Keeping the message goes back to editing it.
    app.dispatch(Action::CancelDelete);
    assert!(app.state.confirm_delete.is_none());
    assert_eq!(app.state.edit().unwrap().item, "e:$mine");
    // Deleting it ends the edit with the message.
    app.dispatch(Action::SaveEdit);
    let effects = app.dispatch(Action::ConfirmDelete);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Delete { item, .. })] if item == "e:$mine"
    ));
    assert!(app.state.edit().is_none());
}

#[test]
fn an_empty_edit_of_a_message_with_files_is_saved_not_deleted() {
    let mut app = editing_app();
    let mut with_file = message("e:$file", true);
    with_file.attachments.push(chat::Attachment {
        name: "a.png".into(),
        description: None,
        size: None,
        image: true,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video: false,
        url: None,
        ..Default::default()
    });
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![with_file]),
    });
    app.dispatch(Action::Edit("e:$file".into()));
    app.dispatch(Action::SetEditText(String::new()));
    assert_eq!(
        edit_command(app.dispatch(Action::SaveEdit)),
        ("e:$file".into(), String::new())
    );
    assert!(app.state.confirm_delete.is_none());
}

#[test]
fn an_edit_ends_with_its_message_or_its_room() {
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::DeleteNow("e:$mine".into()));
    assert!(
        app.state.edit().is_none(),
        "a deleted message can't be edited"
    );
}

/// Files made ready after another room showed wait in the room they were
/// chosen in, not in the one on screen.
#[test]
fn files_made_ready_late_go_to_the_room_they_were_chosen_in() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("private.mp4");
    std::fs::write(&path, b"video").unwrap();
    let mut app = connected();
    let chosen_in = app.state.selected.clone().expect("a room");
    let mut other = (**app
        .state
        .rooms
        .iter()
        .find(|room| room.id == chosen_in)
        .expect("listed"))
    .clone();
    other.id = "other".into();
    app.state.rooms.push(Arc::new(other));
    app.state.selected = Some("other".into());
    app.dispatch(Action::StageIn {
        room: chosen_in.clone(),
        paths: vec![path],
    });
    assert!(
        app.state.staged().is_empty(),
        "nothing in the room on screen"
    );
    assert!(app.state.notice.is_some(), "it says where they are");
    app.state.selected = Some(chosen_in);
    assert_eq!(app.state.staged().len(), 1);
}

/// Encrypted Archives: a message whose file is still being packed doesn't
/// go, as the file would in the clear; the ZIP takes its place, one too
/// large for the room leaves it, and one for a file taken out goes nowhere.
#[test]
fn a_file_being_encrypted_never_goes_in_the_clear() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str, size: u64| {
        let path = folder.path().join(name);
        std::fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    };
    let mut app = connected();
    let zip = |job| Action::ZipStaged {
        room: "dm".into(),
        index: 0,
        job,
    };
    app.dispatch(Action::Stage(vec![file("notes.txt", 10)]));
    app.dispatch(zip(1));
    assert!(app.dispatch(Action::Send).is_empty(), "it waits");
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Not sent yet: a file is still being encrypted. Send it again once it's ready.")
    );
    app.dispatch(Action::StagedZipped {
        job: 1,
        made: Ok(file("large.zip", 51 * 1024 * 1024)),
    });
    assert_eq!(app.state.staged()[0].name, "notes.txt");
    assert_eq!(
        app.state.notice.as_deref(),
        Some("large.zip is 51 MB; files here can be up to 50 MB.")
    );
    app.dispatch(zip(2));
    let archive = file("notes.zip", 200);
    app.dispatch(Action::StagedZipped {
        job: 2,
        made: Ok(archive.clone()),
    });
    assert_eq!(app.state.staged()[0].size, 200);
    app.dispatch(zip(3));
    app.dispatch(Action::Unstage(0));
    app.dispatch(Action::StagedZipped {
        job: 3,
        made: Ok(archive.clone()),
    });
    assert!(app.state.staged().is_empty());
    app.dispatch(Action::Stage(vec![archive.clone()]));
    let Command::Send { files, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(files, vec![archive.into()]);
}

/// A file dragged to another place goes in the new order, its name and its
/// description with it.
#[test]
fn files_dragged_go_in_the_order_they_were_put_in() {
    let folder = tempfile::tempdir().unwrap();
    let files = ["one.png", "two.txt", "three.txt"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, name).unwrap();
        path
    });
    let mut app = connected();
    app.dispatch(Action::Stage(files.to_vec()));
    app.dispatch(Action::ModifyStaged {
        aside: false,
        index: 0,
        name: "sea.png".into(),
        description: "The sea".into(),
        spoiler: false,
    });
    let place = |app: &mut Application, from: usize, to: usize| {
        app.dispatch(Action::PlaceStaged {
            aside: false,
            from,
            to,
        });
        let names: Vec<String> = app
            .state
            .staged()
            .iter()
            .map(|file| file.name.clone())
            .collect();
        names.join(" ")
    };
    assert_eq!(place(&mut app, 0, 2), "two.txt three.txt sea.png");
    assert_eq!(place(&mut app, 2, 0), "sea.png two.txt three.txt");
    // One taken away while another was held: past the end is the end.
    assert_eq!(place(&mut app, 0, 9), "two.txt three.txt sea.png");
    assert_eq!(place(&mut app, 3, 0), "two.txt three.txt sea.png");
    let Command::Send { files, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    let sent: Vec<_> = files
        .iter()
        .map(|file| file.description.as_deref())
        .collect();
    assert_eq!(sent, [None, None, Some("The sea")]);
    assert_eq!(files[2].name.as_deref(), Some("sea.png"));
}

#[test]
fn files_wait_in_the_composer_until_sent() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str, size: u64| {
        let path = folder.path().join(name);
        std::fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    };
    let (picture, notes) = (file("cat.png", 3), file("notes.txt", 2048));
    let big = file("big.mov", 51 * 1024 * 1024);
    let mut app = connected();
    assert!(!app.state.can_send(), "nothing to send yet");
    app.dispatch(Action::Stage(vec![picture.clone(), big, notes.clone()]));
    let staged: Vec<_> = app
        .state
        .staged()
        .iter()
        .map(|file| (file.name.as_str(), file.image))
        .collect();
    assert_eq!(staged, [("cat.png", true), ("notes.txt", false)]);
    assert_eq!(
        app.state.notice.as_deref(),
        Some("big.mov is 51 MB; files here can be up to 50 MB.")
    );
    app.dispatch(Action::Unstage(1));
    app.dispatch(Action::Stage(vec![notes.clone()]));
    assert!(app.state.can_send(), "files alone make a message");
    let Command::Send { body, files, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(
        (body.as_str(), files),
        ("", vec![picture.clone().into(), notes.clone().into()])
    );
    app.apply(Event::SendResult {
        room: "dm".into(),
        body,
        result: Ok(()),
    });
    assert!(
        app.state.staged().is_empty(),
        "sent files leave the composer"
    );
    // Only a network with spoilers marks files as them.
    app.dispatch(Action::Stage(vec![picture.clone(), notes]));
    app.dispatch(Action::ToggleSpoiler(0));
    assert!(
        !app.state.staged()[0].spoiler,
        "Matrix has no spoiler files"
    );
    let room = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "dm")
        .unwrap();
    room.capabilities = Network::Discord.capabilities();
    app.dispatch(Action::ToggleSpoiler(1));
    app.dispatch(Action::ToggleSpoiler(1));
    app.dispatch(Action::ToggleSpoiler(0));
    let Command::Send { files, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    let spoilers: Vec<_> = files.iter().map(|file| file.spoiler).collect();
    assert_eq!(spoilers, [true, false]);
    assert_eq!(
        (files[0].name.as_ref(), files[0].description.as_ref()),
        (None, None)
    );
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: String::new(),
        result: Ok(()),
    });
    // Modify Attachment: a new name (no folders in it), a description, and
    // the spoiler; an empty name keeps the file's own.
    app.dispatch(Action::Stage(vec![picture.clone()]));
    app.dispatch(Action::ModifyStaged {
        aside: false,
        index: 0,
        name: " sunset/beach.png ".into(),
        description: " The sea at dusk ".into(),
        spoiler: true,
    });
    let staged = &app.state.staged()[0];
    assert_eq!(
        (
            staged.name.as_str(),
            staged.description.as_str(),
            staged.spoiler
        ),
        ("sunset_beach.png", "The sea at dusk", true)
    );
    let Command::Send { files, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(files[0].name.as_deref(), Some("sunset_beach.png"));
    assert_eq!(files[0].description.as_deref(), Some("The sea at dusk"));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: String::new(),
        result: Ok(()),
    });
    app.dispatch(Action::Stage(vec![picture.clone()]));
    let own = app.state.staged()[0].name.clone();
    app.dispatch(Action::ModifyStaged {
        aside: false,
        index: 0,
        name: "  ".into(),
        description: String::new(),
        spoiler: false,
    });
    assert_eq!(
        app.state.staged()[0].name,
        own,
        "an empty name keeps its own"
    );
    app.dispatch(Action::Unstage(0));
    app.dispatch(Action::Stage(vec![picture.clone(); chat::MAX_FILES + 1]));
    assert_eq!(app.state.staged().len(), chat::MAX_FILES);
    assert_eq!(
        app.state.notice.as_deref(),
        Some("A message carries up to 10 files.")
    );
    assert!(!app.state.can_attach());
    app.state.notice = None;
    app.dispatch(Action::Stage(vec![picture]));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("A message carries up to 10 files."),
        "a paste into a full message says why it's refused"
    );
}

#[test]
fn a_drop_is_refused_whole_as_discords_client_refuses_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str, size: u64| {
        let path = folder.path().join(name);
        std::fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    };
    let (picture, big) = (file("cat.png", 3), file("big.mov", 51 * 1024 * 1024));
    let mut app = connected();
    assert_eq!(app.state.drop_refusal(std::slice::from_ref(&picture)), None);
    let refusal = app.state.drop_refusal(&[picture.clone(), big]).unwrap();
    assert_eq!(
        (refusal.title(), refusal.help()),
        (
            "Your files are too powerful",
            "Max file size is 50.00 MB please.".into()
        )
    );
    let refusal = app
        .state
        .drop_refusal(&[picture.clone(), folder.path().into()])
        .unwrap();
    assert_eq!(refusal, chat::Refusal::Invalid, "a folder isn't a file");
    assert_eq!(app.state.drop_refusal(&[]), Some(chat::Refusal::Invalid));
    // The files already waiting count.
    app.dispatch(Action::Stage(vec![picture.clone(); 4]));
    assert_eq!(app.state.drop_refusal(&vec![picture.clone(); 6]), None);
    let refusal = app.state.drop_refusal(&vec![picture; 7]).unwrap();
    assert_eq!(
        (refusal.title(), refusal.help()),
        (
            "Too many uploads!",
            "You can only upload 10 files at a time!".into()
        )
    );
}

#[test]
fn uploads_name_their_destination_as_discord_does() {
    let mut app = connected();
    fn room(app: &mut Application) -> &mut ChatRoom {
        let id = app.state.selected.clone().unwrap();
        app.state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == id)
            .unwrap()
    }
    room(&mut app).name = "Sam".into();
    room(&mut app).direct = true;
    room(&mut app).members = 2;
    room(&mut app).person = Some("sam".into());
    assert_eq!(app.state.upload_destination(), "@Sam");
    room(&mut app).members = 3;
    assert_eq!(app.state.upload_destination(), "Sam", "a group DM");
    room(&mut app).direct = false;
    assert_eq!(app.state.upload_destination(), "#Sam");
    room(&mut app).parent = Some("general".into());
    assert_eq!(app.state.upload_destination(), "\"Sam\"", "a thread");
}

#[cfg(feature = "discord")]
#[test]
fn a_chat_with_a_password_sends_encrypted_parts_that_fit() {
    use backcord_discord::secret;
    let mut app = discord_server();
    let room = "discord:10:11".to_owned();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(room.clone()));
    app.state.room_ready = true;
    secret::set(
        "11",
        Some(secret::Chat {
            password: "correct horse battery".into(),
            send: true,
        }),
    );
    crate::security::test_encrypted_messages(true);
    crate::extras::test_split_long(true);
    app.state.drafts.insert(room, "parola ".repeat(400));
    let sends: Vec<String> = app
        .dispatch(Action::Send)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Send { body, .. }) => Some(body),
            _ => None,
        })
        .collect();
    crate::extras::test_split_long(false);
    crate::security::test_encrypted_messages(false);
    let key = secret::key("11").expect("its key");
    secret::set("11", None);
    assert!(sends.len() >= 2, "{} parts", sends.len());
    assert!(sends.iter().all(|part| part.chars().count() <= 2000));
    assert!(sends.iter().all(|part| secret::is_sealed(part)));
    let opened: Vec<String> = sends
        .iter()
        .map(|part| secret::open(&key, "11", part).expect("it opens"))
        .collect();
    assert_eq!(opened.join(" ").split_whitespace().count(), 400);
}

#[cfg(feature = "discord")]
#[test]
fn a_long_message_goes_in_parts_in_order_with_split_long_messages() {
    let mut app = discord_server();
    let room = "discord:10:11".to_owned();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(room.clone()));
    app.state.room_ready = true;
    let long = "word ".repeat(1000);
    app.state.drafts.insert(room.clone(), long.clone());
    // Off, it isn't sent, and says why.
    crate::extras::test_split_long(false);
    let effects = app.dispatch(Action::Send);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Send { .. })))
    );
    assert!(app.state.can_send_in(&room), "can send in #general");
    let notice = app.state.notice.clone().unwrap_or_default();
    assert!(notice.contains("2000"), "{notice}");
    // On, it goes as parts of at most 2,000 characters, in order.
    crate::extras::test_split_long(true);
    let sends: Vec<String> = app
        .dispatch(Action::Send)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Send { body, .. }) => Some(body),
            _ => None,
        })
        .collect();
    crate::extras::test_split_long(false);
    assert_eq!(sends.len(), 3);
    assert!(sends.iter().all(|part| part.chars().count() <= 2000));
    assert_eq!(sends.join(" ").split_whitespace().count(), 1000);
    // The draft stays until the last part is sent.
    for _ in 0..2 {
        app.apply(Event::SendResult {
            room: room.clone(),
            body: String::new(),
            result: Ok(()),
        });
        assert_eq!(app.state.drafts.get(&room), Some(&long));
    }
    app.apply(Event::SendResult {
        room: room.clone(),
        body: String::new(),
        result: Ok(()),
    });
    assert!(!app.state.drafts.contains_key(&room));
}

/// Cut where it was chosen, sent silently too; changed since, a message is
/// cut as ever.
#[cfg(feature = "discord")]
#[test]
fn a_long_message_goes_cut_where_it_was_chosen() {
    let mut app = discord_server();
    let room = "discord:10:11".to_owned();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(room.clone()));
    app.state.room_ready = true;
    let long = format!("Hello.\n{}", "word ".repeat(450));
    let mut sends = |text: &str, chosen: &str, cuts: &[usize]| -> Vec<String> {
        app.state.drafts.insert(room.clone(), text.to_owned());
        app.state.sending = None;
        app.dispatch(Action::SplitAt {
            room: room.clone(),
            text: chosen.to_owned(),
            cuts: cuts.to_vec(),
        });
        app.dispatch(Action::Send)
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Send { body, .. }) => Some(body),
                _ => None,
            })
            .collect()
    };
    crate::extras::test_split_long(true);
    let parts = sends(&long, &long, &[7, 7 + 500]);
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], "Hello.");
    assert_eq!(parts[1].split_whitespace().count(), 100);
    assert_eq!(parts[2].split_whitespace().count(), 350);
    // Sent silently, the cuts are the same.
    let silent = format!("@silent {long}");
    let parts = sends(&silent, &silent, &[8 + 7]);
    assert_eq!(parts[0], "Hello.");
    assert!(!parts.iter().any(|part| part.contains('\u{FDD0}')));
    // Written on since: cut where it breaks best.
    let more = format!("{long}more");
    let parts = sends(&more, &long, &[7]);
    assert!(parts[0].len() > 1000, "{}", parts[0]);
    crate::extras::test_split_long(false);
}

/// `connected()` with its DM taking voice messages.
fn voice_messages_allowed(app: &mut Application) {
    let dm = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "dm")
        .unwrap();
    dm.voice_messages = true;
}

fn clip() -> chat::VoiceClip {
    chat::VoiceClip {
        duration_ms: 2500,
        waveform: vec![0, 128, 255],
    }
}

#[test]
fn a_voice_message_goes_alone_as_its_recording_and_leaves_the_draft() {
    let mut app = connected();
    let path = std::path::PathBuf::from("voice-message.ogg");
    let send = |app: &mut Application| {
        app.dispatch(Action::SendVoiceMessage {
            room: "dm".into(),
            path: path.clone(),
            clip: clip(),
        })
    };
    assert!(send(&mut app).is_empty(), "not where it may not");
    voice_messages_allowed(&mut app);
    app.dispatch(Action::SetDraft("half written".into()));
    app.state.compose.insert(
        "dm".into(),
        Compose::Reply {
            item: "d:5".into(),
            author: "Bob".into(),
            body: "hi".into(),
            emoji: vec![],
            ping: false,
        },
    );
    let effects = send(&mut app);
    let sent = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Send {
            room,
            body,
            reply,
            options,
            files,
        }) if room == "dm" => Some((body, reply, options, files)),
        _ => None,
    });
    let (body, reply, options, files) = sent.expect("sent");
    assert!(body.is_empty());
    assert_eq!(
        reply.as_deref(),
        Some("d:5"),
        "as the reply the composer held"
    );
    assert!(options.quiet_reply);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, path);
    assert_eq!(files[0].voice, Some(clip()));
    assert!(
        !app.state.compose.contains_key("dm"),
        "the reply went with it"
    );
    assert_eq!(
        app.state.drafts.get("dm").map(String::as_str),
        Some("half written")
    );
}

#[test]
fn a_recording_plays_before_it_goes_and_stops_as_it_does() {
    let mut app = connected();
    voice_messages_allowed(&mut app);
    let path = std::path::PathBuf::from("voice-message.ogg");
    let play = |app: &mut Application| {
        app.dispatch(Action::PlayRecording {
            room: "dm".into(),
            path: path.clone(),
        })
    };
    assert!(matches!(
        play(&mut app).as_slice(),
        [Effect::Backend(Command::PlayVoiceMessage { item, index: 0, .. })]
            if *item == chat::recorded_item(&path)
    ));
    assert!(
        app.state
            .voice_message
            .as_ref()
            .is_some_and(|playing| playing.playing)
    );
    assert!(matches!(
        play(&mut app).as_slice(),
        [Effect::Backend(Command::PauseVoiceMessage)]
    ));
    play(&mut app);
    let effects = app.dispatch(Action::SendVoiceMessage {
        room: "dm".into(),
        path: path.clone(),
        clip: clip(),
    });
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::StopVoiceMessage))),
        "the recording stopped playing"
    );
    assert!(app.state.voice_message.is_none(), "it stopped as it went");
}

/// A Silent Edit asked of a message that can't be edited leaves the edit
/// already open as it was: silent, saving it would send that message again
/// and delete the old one.
#[test]
fn a_silent_edit_refused_leaves_another_edit_plain() {
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SilentEdit("e:$bob".into()));
    assert!(
        app.state
            .edit()
            .is_some_and(|edit| edit.item == "e:$mine" && !edit.silent)
    );
}

/// Silent Edit saves the new text as a quiet new message answering what the
/// old one answered, and deletes the old one; one with files isn't taken.
#[test]
fn a_silent_edit_resends_quietly_and_deletes_the_old_one() {
    let mut app = editing_app();
    app.dispatch(Action::SilentEdit("e:$mine".into()));
    assert!(app.state.edit().is_some_and(|edit| edit.silent));
    app.dispatch(Action::SetEditText("Better words".into()));
    let effects = app.dispatch(Action::SaveEdit);
    match effects.as_slice() {
        [
            Effect::Backend(Command::Send {
                body,
                options,
                reply: None,
                files,
                ..
            }),
            Effect::Backend(Command::Delete {
                item, scrub: false, ..
            }),
        ] => {
            assert_eq!(body, "Better words");
            assert!(options.silent && options.quiet_reply);
            assert!(files.is_empty());
            assert_eq!(item, "e:$mine");
        }
        other => panic!("expected a send and a delete, got {} effects", other.len()),
    }
    // A plain edit stays an edit.
    let mut app = editing_app();
    app.dispatch(Action::Edit("e:$mine".into()));
    app.dispatch(Action::SetEditText("Plain".into()));
    assert_eq!(edit_command(app.dispatch(Action::SaveEdit)).1, "Plain");
}

/// A reply from a notification for a Matrix room that isn't on screen
/// can't go: it says so, in the window and as a notification, rather than
/// vanishing. One for the room on screen sends, unless another message is
/// still sending.
#[test]
fn a_reply_from_a_notification_that_cant_go_says_so() {
    let mut app = connected();
    let effects = app.dispatch(Action::ReplyFromNotification {
        room: "general".into(),
        text: "On my way".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Notify(alert)] if alert.room == "general"
            && alert.notice == Some(chat::OwnNotice::Unsent)
    ));
    assert!(app.state.notice.is_some());
    assert!(app.state.sending.is_none());
    let effects = app.dispatch(Action::ReplyFromNotification {
        room: "dm".into(),
        text: "On my way".into(),
    });
    assert!(matches!(
        send_command(effects),
        Command::Send { room, body, .. } if room == "dm" && body == "On my way"
    ));
    let effects = app.dispatch(Action::ReplyFromNotification {
        room: "dm".into(),
        text: "Again".into(),
    });
    assert!(matches!(effects.as_slice(), [Effect::Notify(_)]));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't send your reply: another message is still sending.")
    );
}

/// A reply from a notification for a Discord channel that isn't open goes
/// straight to Discord, made as the composer makes a message (`@silent`
/// here), leaving that channel's draft as it was. One Discord refuses
/// says so in the window as well as by its notification, since no
/// timeline shows it; while Discord is away, it's refused at once.
#[test]
#[cfg(feature = "discord")]
fn a_reply_from_a_notification_goes_to_a_discord_channel_not_open() {
    let mut app = discord_server();
    app.state.discord_online = true;
    let general = "discord:10:11";
    app.state
        .drafts
        .insert(general.into(), "Half written".into());
    let effects = app.dispatch(Action::ReplyFromNotification {
        room: general.into(),
        text: "@silent On my way".into(),
    });
    let Command::Send {
        room,
        body,
        reply,
        options,
        files,
    } = send_command(effects)
    else {
        unreachable!()
    };
    assert_eq!((room.as_str(), body.as_str()), (general, "On my way"));
    assert!(options.silent && reply.is_none() && files.is_empty());
    assert_eq!(app.state.sending.as_deref(), Some(general));
    assert_eq!(
        app.state.drafts.get(general).map(String::as_str),
        Some("Half written")
    );
    app.apply(Event::SendResult {
        room: general.into(),
        body: "On my way".into(),
        result: Ok(()),
    });
    assert!(app.state.sending.is_none() && app.state.notice.is_none());
    assert_eq!(
        app.state.drafts.get(general).map(String::as_str),
        Some("Half written")
    );
    let effects = app.apply(Event::SendFailed {
        room: general.into(),
        body: "On my way".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Notify(alert)] if alert.notice == Some(chat::OwnNotice::Unsent)
    ));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Your message failed to send!")
    );
    app.state.discord_online = false;
    let effects = app.dispatch(Action::ReplyFromNotification {
        room: general.into(),
        text: "Hi".into(),
    });
    assert!(matches!(effects.as_slice(), [Effect::Notify(_)]));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't send your reply: you can't send messages there now.")
    );
}

#[test]
fn a_voice_message_waits_for_the_message_being_sent() {
    let mut app = connected();
    voice_messages_allowed(&mut app);
    let send = |app: &mut Application| {
        app.dispatch(Action::SendVoiceMessage {
            room: "dm".into(),
            path: "voice-message.ogg".into(),
            clip: clip(),
        })
    };
    app.dispatch(Action::SetDraft("text first".into()));
    send_command(app.dispatch(Action::Send));
    assert!(send(&mut app).is_empty(), "one message at a time");
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: "text first".into(),
        result: Ok(()),
    });
    assert_eq!(app.state.draft(), "", "the text's answer cleared its draft");
    assert!(!send(&mut app).is_empty());
    assert_eq!(app.state.sending.as_deref(), Some("dm"));
    app.dispatch(Action::SetDraft("next".into()));
    app.apply(Event::SendResult {
        room: "dm".into(),
        body: String::new(),
        result: Ok(()),
    });
    assert!(app.state.sending.is_none());
    assert_eq!(
        app.state.draft(),
        "next",
        "the voice message's answer leaves it"
    );
}
