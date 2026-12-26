//! What the composer holds beside its draft, kept and put back after a start
//! (`application/unfinished.rs`).

use super::{composer_extras::discord_channel, *};
use crate::chat::{Staged, Unfinished, UnfinishedEdit, UnfinishedReply};

/// What the backend is last told to keep of a room.
fn kept(effects: &[Effect]) -> Option<&Unfinished> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::KeepUnfinished { what, .. })) => {
            Some(&**what)
        }
        _ => None,
    })
}

fn sends(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Backend(Command::Send { .. } | Command::Edit { .. })
        )
    })
}

fn edit(item: &str, text: &str) -> UnfinishedEdit {
    UnfinishedEdit {
        item: item.into(),
        text: text.into(),
        // As many as `discord_channel` gives it.
        own_files: usize::from(item == "d:6"),
        removed: Vec::new(),
        added: Vec::new(),
        silent: false,
    }
}

fn back(app: &mut Application, what: Unfinished, gone: bool) -> Vec<Effect> {
    let room = app.state.selected.clone().expect("a room");
    app.apply(Event::Unfinished {
        room,
        what: Box::new(what),
        gone,
    })
}

#[test]
fn the_reply_the_edit_and_the_files_are_kept_as_they_change() {
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "more").unwrap();
    let mut app = discord_channel();
    assert!(kept(&app.dispatch(Action::SetDraft("Hi".into()))).is_none());
    let effects = app.dispatch(Action::Reply("d:5".into()));
    let reply = kept(&effects).and_then(|what| what.reply.as_ref());
    assert_eq!(reply.map(|reply| reply.item.as_str()), Some("d:5"));
    // The text is the draft's, and what's kept already isn't told again.
    assert!(kept(&app.dispatch(Action::SetDraft("Hi there".into()))).is_none());

    // An edit just opened isn't one under way.
    assert!(kept(&app.dispatch(Action::Edit("d:6".into()))).is_none());
    let effects = app.dispatch(Action::SetEditText("Half wri".into()));
    let what = kept(&effects).expect("kept");
    assert_eq!(what.edit, Some(edit("d:6", "Half wri")));
    assert!(what.reply.is_some());
    let effects = app.dispatch(Action::CancelEdit);
    assert_eq!(kept(&effects).expect("kept").edit, None);

    let effects = app.dispatch(Action::Stage(vec![notes.clone()]));
    assert_eq!(kept(&effects).expect("kept").files[0].path, notes);
    app.dispatch(Action::CancelCompose);
    let effects = app.dispatch(Action::Unstage(0));
    assert_eq!(kept(&effects), Some(&Unfinished::default()), "cleared");
}

#[test]
fn what_an_earlier_run_left_comes_back_and_nothing_goes() {
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "more").unwrap();
    let mut app = discord_channel();
    let what = Unfinished {
        reply: Some(UnfinishedReply {
            item: "d:5".into(),
            author: "Bob".into(),
            body: "Lunch?".into(),
            emoji: Vec::new(),
            ping: false,
        }),
        files: vec![Staged::read(notes, 100).unwrap()],
        edit: Some(edit("d:6", "Half wri")),
    };
    let effects = back(&mut app, what.clone(), false);
    assert!(!sends(&effects));
    assert_eq!(kept(&effects), Some(&what), "still kept");
    assert!(matches!(
        app.state.compose(),
        Some(Compose::Reply { item, ping: false, .. }) if item == "d:5"
    ));
    assert_eq!(app.state.staged(), what.files);
    let open = app.state.edit_come_back().expect("the edit is open");
    assert_eq!(
        (open.item.as_str(), open.text.as_str()),
        ("d:6", "Half wri")
    );
    assert_eq!(open.original, "Body of d:6");
    let said = app.state.notice.as_deref().unwrap_or_default();
    assert!(!said.starts_with("Files"));
}

#[test]
fn what_was_chosen_since_wins_and_a_file_gone_is_said() {
    let mut app = discord_channel();
    app.dispatch(Action::Reply("d:5".into()));
    let what = Unfinished {
        reply: Some(UnfinishedReply {
            item: "d:1".into(),
            author: "Bob".into(),
            body: "Older".into(),
            emoji: Vec::new(),
            ping: true,
        }),
        ..Unfinished::default()
    };
    back(&mut app, what, true);
    assert!(matches!(
        app.state.compose(),
        Some(Compose::Reply { item, .. }) if item == "d:5"
    ));
    assert!(app.state.notice.is_some());
}

#[test]
fn an_edit_waits_for_its_message_and_one_saved_doesnt_open() {
    let mut app = discord_channel();
    let what = Unfinished {
        edit: Some(edit("d:4", "Half wri")),
        ..Unfinished::default()
    };
    let effects = back(&mut app, what.clone(), false);
    assert!(app.state.edit().is_none(), "its message isn't loaded");
    assert_eq!(kept(&effects), Some(&what), "kept until it is");
    let mut messages = app.state.messages.to_vec();
    messages.insert(0, Arc::new(message("d:4", true)));
    app.state.messages = Arc::new(messages);
    app.apply(Event::Sync(true));
    assert_eq!(app.state.edit().expect("open").text, "Half wri");

    // Saved just before BACKCORD ended: the message has the text.
    let mut app = discord_channel();
    let what = Unfinished {
        edit: Some(edit("d:6", "Body of d:6")),
        ..Unfinished::default()
    };
    let effects = back(&mut app, what, false);
    assert!(app.state.edit().is_none());
    assert_eq!(kept(&effects), Some(&Unfinished::default()));
}

/// Signing out empties the composers, which mustn't clear what's kept for
/// the account's return.
#[test]
fn an_account_that_leaves_keeps_what_it_held() {
    let mut app = discord_channel();
    app.dispatch(Action::Reply("d:5".into()));
    let effects = app.apply(Event::LoggedOut);
    assert!(app.state.compose().is_none());
    assert!(kept(&effects).is_none());
}

/// Undo Send takes the reply out of the composer: until the message goes,
/// it's kept as its text is.
#[test]
fn what_undo_send_holds_stays_kept() {
    let mut app = discord_channel();
    app.dispatch(Action::Reply("d:5".into()));
    app.dispatch(Action::SetDraft("Hello".into()));
    let effects = app.dispatch(Action::Sendguard(SendguardAct::Hold(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    )));
    assert_eq!(app.sendguard_held().len(), 1);
    assert!(app.state.compose().is_none());
    assert!(kept(&effects).is_none(), "nothing changed on disk");
}

/// Something chosen before the disk was read threw the rest away.
#[test]
fn what_was_chosen_since_goes_beside_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, name).unwrap();
        path
    };
    let (old, new) = (file("old.txt"), file("new.txt"));
    let read = |path: &std::path::PathBuf| Staged::read(path.clone(), 100).unwrap();
    let what = Unfinished {
        reply: None,
        files: vec![read(&old), read(&new)],
        edit: Some(edit("d:6", "Half wri")),
    };
    let mut app = discord_channel();
    app.dispatch(Action::Reply("d:5".into()));
    app.dispatch(Action::Stage(vec![new.clone()]));
    let effects = back(&mut app, what.clone(), false);
    assert!(!sends(&effects));
    let paths: Vec<_> = app.state.staged().iter().map(|file| &file.path).collect();
    assert_eq!(paths, [&old, &new], "each once, the older first");
    assert!(app.state.compose().is_some());
    assert_eq!(app.state.edit().expect("open").text, "Half wri");
    let told = kept(&effects).expect("told whole");
    assert!(told.reply.is_some() && told.files.len() == 2 && told.edit.is_some());

    // The same while Undo Send holds a message.
    let mut app = discord_channel();
    app.dispatch(Action::SetDraft("Hello".into()));
    app.dispatch(Action::Sendguard(SendguardAct::Hold(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    )));
    assert_eq!(app.sendguard_held().len(), 1);
    back(&mut app, what, false);
    assert_eq!(app.state.staged().len(), 2);
}

/// Files over the upload limit went without a word, and from the disk too.
#[test]
fn files_too_large_by_now_are_said_and_stay_kept_until_a_change() {
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "more").unwrap();
    let what = Unfinished {
        reply: Some(UnfinishedReply {
            item: "d:5".into(),
            author: "Bob".into(),
            body: "Lunch?".into(),
            emoji: Vec::new(),
            ping: false,
        }),
        files: vec![Staged::read(notes, 100).unwrap()],
        edit: Some(edit("d:6", "Half wri")),
    };
    let small = || {
        let mut app = discord_channel();
        Arc::make_mut(&mut app.state.rooms[0]).upload_limit = 3;
        app
    };
    let mut app = small();
    let effects = back(&mut app, what.clone(), false);
    assert!(app.state.staged().is_empty());
    let said = app.state.notice.as_deref().unwrap_or_default();
    assert!(said.contains("larger than"));
    assert_eq!(kept(&effects), Some(&what), "still kept");
    // Neither typing nor the edit touches them.
    assert!(kept(&app.dispatch(Action::SetDraft("Hi".into()))).is_none());
    let effects = app.dispatch(Action::CancelEdit);
    assert_eq!(kept(&effects).expect("kept").files, what.files);
    let effects = app.dispatch(Action::CancelCompose);
    assert_eq!(kept(&effects), Some(&Unfinished::default()));

    // One moved or deleted beside: both are said.
    let mut app = small();
    back(&mut app, what, true);
    let said = app.state.notice.as_deref().unwrap_or_default();
    assert!(said.contains("deleted") && said.contains("larger than"));
}

/// A message's files changed elsewhere while its edit was under way: what was
/// taken off mustn't be taken for others.
#[test]
fn files_taken_off_are_counted_among_those_the_edit_opened_with() {
    let more_files = |app: &mut Application| {
        let mut messages = app.state.messages.to_vec();
        let at = messages
            .iter()
            .position(|message| message.item == "d:6")
            .expect("its message");
        Arc::make_mut(&mut messages[at]).own_files = 2;
        app.state.messages = Arc::new(messages);
    };
    let mut app = discord_channel();
    app.dispatch(Action::Edit("d:6".into()));
    app.dispatch(Action::ToggleEditFile(0));
    more_files(&mut app);
    let effects = app.dispatch(Action::SetEditText("Half wri".into()));
    let what = kept(&effects).expect("kept").clone();
    let under_way = what.edit.as_ref().expect("the edit");
    assert_eq!((under_way.own_files, &*under_way.removed), (1, &[0][..]));

    let mut again = discord_channel();
    more_files(&mut again);
    back(&mut again, what, false);
    let open = again.state.edit().expect("open");
    assert_eq!((open.text.as_str(), open.own_files), ("Half wri", 2));
    assert!(open.removed.is_empty());

    // Saved while it's written on, it counts what the message has then.
    let sent = app.state.edit.clone().expect("open");
    app.dispatch(Action::SetEditText("Half written".into()));
    app.state.edit_saved(sent);
    let edit = app.state.edit().expect("still open");
    assert_eq!((edit.own_files, edit.removed.len()), (0, 0));
}
