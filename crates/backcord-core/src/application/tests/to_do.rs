//! The searches saved and the inbox's To do: what each list holds, and that
//! Discord hears of none of it.

use super::*;
use crate::application::{SEARCH_NAME, ShelfInput, ToDoInput, refuse_changes};

const GENERAL: &str = "discord:10:11";

/// #general open, with six messages.
fn in_general() -> Application {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(GENERAL.into()));
    app.apply(window(GENERAL, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: GENERAL.into(),
        messages: timeline(
            (100..=105)
                .map(|id| message(&format!("d:{id}"), false))
                .collect(),
        ),
    });
    // The first asks for what the disk has, which the tests have none of.
    app.dispatch(Action::ToDo(ToDoInput::Read { again: false }));
    app
}

/// Does it, which asks nothing of Discord.
#[track_caller]
fn quietly(app: &mut Application, input: ToDoInput) {
    let effects = app.dispatch(Action::ToDo(input));
    assert!(effects.is_empty(), "{} effects", effects.len());
}

fn save(place: &str, text: &str, name: &str) -> ToDoInput {
    ToDoInput::SaveSearch {
        place: place.into(),
        text: text.into(),
        name: name.into(),
    }
}

fn later(room: &str, later: bool) -> ToDoInput {
    ToDoInput::Later {
        room: room.into(),
        later,
    }
}

/// A one-to-one conversation whose latest message came `at`.
fn conversation(id: &str, at: u64, own: bool) -> ChatRoom {
    ChatRoom {
        person: Some(format!("discord:{id}")),
        preview: Some(Box::new(chat::RequestPreview {
            text: "Are you there?".into(),
            emoji: vec![],
            files: 0,
            at,
            own,
        })),
        ..preview_room(&format!("discord:@me:{id}"), id, true, 2)
    }
}

#[test]
fn searches_are_saved_for_their_place_and_named() {
    let mut app = in_general();
    quietly(&mut app, save("discord:10", "  from: annie ", ""));
    quietly(&mut app, save("discord:20", "tickets", ""));
    quietly(&mut app, save("discord:10", " ", ""));
    let to_do = &app.state.bookmarks.to_do;
    assert!(to_do.saved("discord:10", "from: annie"));
    assert!(!to_do.saved("discord:20", "from: annie"), "each its own");
    assert_eq!(to_do.searches.len(), 2, "blank words aren't one");

    // Saved again with a name, it's the same one.
    let long = "n".repeat(SEARCH_NAME + 5);
    quietly(&mut app, save("discord:10", "from: annie", &long));
    let named: Vec<usize> = app
        .state
        .bookmarks
        .to_do
        .searches_of("discord:10")
        .map(|search| search.name.chars().count())
        .collect();
    assert_eq!(named, [SEARCH_NAME]);
    quietly(
        &mut app,
        ToDoInput::RemoveSearch {
            place: "discord:10".into(),
            text: "from: annie".into(),
        },
    );
    assert!(!app.state.bookmarks.to_do.saved("discord:10", "from: annie"));

    // One too many says so.
    for number in 0..60 {
        quietly(&mut app, save("discord:10", &format!("word {number}"), ""));
    }
    assert_eq!(app.state.bookmarks.to_do.searches.len(), 50);
    let notice = app.state.notice.as_deref();
    assert_eq!(notice, Some("You can save at most 50 searches."));
}

#[test]
fn a_chat_read_later_keeps_how_far_it_was_read() {
    let mut app = in_general();
    quietly(&mut app, later(GENERAL, true));
    quietly(&mut app, later("discord:10:12", true));
    quietly(&mut app, later(GENERAL, true));
    let rooms = |app: &Application| -> Vec<String> {
        let later = &app.state.bookmarks.to_do.later;
        later.iter().map(|later| later.room.clone()).collect()
    };
    assert_eq!(
        rooms(&app),
        [GENERAL, "discord:10:12"],
        "once each, in order"
    );

    let reached = |item: &str| ToDoInput::Reached {
        room: GENERAL.into(),
        item: item.into(),
    };
    quietly(&mut app, reached("d:103"));
    // Reading older messages again doesn't take it back.
    quietly(&mut app, reached("d:101"));
    let kept = app.state.bookmarks.to_do.later[0].reached.clone();
    assert_eq!(kept.as_deref(), Some("d:103"));

    // Continue shows the chat, which stays until it's done with.
    app.dispatch(Action::SelectRoom("discord:10:13".into()));
    app.dispatch(Action::ToDo(ToDoInput::Continue(GENERAL.into())));
    assert_eq!(app.state.selected.as_deref(), Some(GENERAL));
    assert!(app.state.bookmarks.to_do.is_later(GENERAL));
    quietly(&mut app, later(GENERAL, false));
    assert_eq!(rooms(&app), ["discord:10:12"]);
}

#[test]
fn a_task_keeps_its_message_and_is_ticked() {
    let mut app = in_general();
    quietly(&mut app, ToDoInput::TaskOf("d:103".into()));
    quietly(&mut app, ToDoInput::TaskOf("d:103".into()));
    quietly(&mut app, ToDoInput::TaskOf("d:999".into()));
    quietly(&mut app, ToDoInput::TaskTyped("  Buy milk ".into()));
    quietly(&mut app, ToDoInput::TaskTyped("  ".into()));
    let tasks = app.state.bookmarks.to_do.tasks.clone();
    let texts: Vec<&str> = tasks.iter().map(|task| task.text.as_str()).collect();
    assert_eq!(texts, ["Body of d:103", "Buy milk"]);
    let from = tasks[0].message.as_ref().expect("its message");
    assert_eq!((from.room.as_str(), from.item.as_str()), (GENERAL, "d:103"));
    assert!(app.state.bookmarks.to_do.has_task("d:103"));

    let id = tasks[1].id.clone();
    let write = |text: &str| ToDoInput::TaskText {
        id: id.clone(),
        text: text.into(),
    };
    quietly(&mut app, write("Buy bread"));
    quietly(&mut app, write(" "));
    assert_eq!(app.state.bookmarks.to_do.tasks[1].text, "Buy bread");

    let tick = |id: &str, done| ToDoInput::Tick {
        id: id.into(),
        done,
    };
    quietly(&mut app, tick("d:103", true));
    assert!(!app.state.bookmarks.to_do.has_task("d:103"));
    // Made of the same message again, it's to do again.
    quietly(&mut app, ToDoInput::TaskOf("d:103".into()));
    assert!(app.state.bookmarks.to_do.has_task("d:103"));
    quietly(&mut app, tick(&id, true));
    quietly(&mut app, tick(&id, false));
    assert_eq!(app.state.bookmarks.to_do.tasks[1].done_at, None);

    quietly(&mut app, tick("d:103", true));
    quietly(&mut app, ToDoInput::ClearDone);
    assert_eq!(app.state.bookmarks.to_do.tasks.len(), 1);
    quietly(&mut app, ToDoInput::RemoveTask(id));
    assert!(app.state.bookmarks.to_do.tasks.is_empty());
}

#[test]
fn too_many_tasks_let_go_of_those_done_first() {
    let mut app = in_general();
    for number in 0..500 {
        quietly(&mut app, ToDoInput::TaskTyped(format!("Task {number}")));
    }
    quietly(&mut app, ToDoInput::TaskTyped("One more".into()));
    assert_eq!(app.state.bookmarks.to_do.tasks.len(), 500);
    let notice = app.state.notice.as_deref();
    assert_eq!(notice, Some("You can have at most 500 tasks."));
    let first = app.state.bookmarks.to_do.tasks[0].id.clone();
    quietly(
        &mut app,
        ToDoInput::Tick {
            id: first.clone(),
            done: true,
        },
    );
    quietly(&mut app, ToDoInput::TaskTyped("One more".into()));
    let tasks = &app.state.bookmarks.to_do.tasks;
    assert_eq!(tasks.len(), 500);
    assert!(tasks.iter().all(|task| task.id != first));
}

#[test]
fn the_drafts_are_listed_deleted_and_put_back() {
    let mut app = in_general();
    app.state.drafts.insert(GENERAL.into(), "See you".into());
    app.state.drafts.insert("discord:10:13".into(), "  ".into());
    assert_eq!(app.state.written_drafts(), [(GENERAL, "See you")]);
    let draft = |text: &str| {
        Action::ToDo(ToDoInput::Draft {
            room: GENERAL.into(),
            text: text.into(),
        })
    };
    // Kept on disk, and nobody sees typing.
    let saved = |effects: &[Effect], text: &str| {
        matches!(
            effects,
            [Effect::Backend(Command::SaveDraft { room, body })]
                if room == GENERAL && body == text
        )
    };
    assert!(saved(&app.dispatch(draft("")), ""));
    assert!(app.state.written_drafts().is_empty());
    assert!(saved(&app.dispatch(draft("See you")), "See you"));
    assert_eq!(app.state.written_drafts().len(), 1);
    // What was written since stays.
    app.state.drafts.insert(GENERAL.into(), "New".into());
    assert!(app.dispatch(draft("See you")).is_empty());
    assert_eq!(app.state.written_drafts(), [(GENERAL, "New")]);
}

#[test]
fn whoever_waits_is_listed_until_no_reply_is_needed() {
    let mut app = in_general();
    let request = ChatRoom {
        request: true,
        ..conversation("4", 1, false)
    };
    let official = ChatRoom {
        official: true,
        ..conversation("5", 1, false)
    };
    let group = ChatRoom {
        person: None,
        ..conversation("6", 1, false)
    };
    let rooms = [
        conversation("1", 3_000, false),
        conversation("2", 2_000, false),
        conversation("3", 1_000, true),
        request,
        official,
        group,
    ];
    app.state.rooms.extend(rooms.into_iter().map(Arc::new));
    let waiting = |app: &Application| -> Vec<String> {
        let waiting = app.state.waiting_for_you();
        waiting.iter().map(|room| room.name.clone()).collect()
    };
    assert_eq!(waiting(&app), ["2", "1"], "the longest wait first");
    quietly(&mut app, ToDoInput::NoReply("discord:@me:2".into()));
    assert_eq!(waiting(&app), ["1"]);
    // They write again.
    let room = app.state.rooms.iter_mut().find(|room| room.name == "2");
    *room.expect("the conversation") = Arc::new(conversation("2", 4_000, false));
    assert_eq!(waiting(&app), ["1", "2"]);
}

/// What was done while the disk was being read is in the lists after it, and
/// an answer to an earlier read isn't taken.
#[test]
fn a_read_of_the_disk_loses_nothing_done_meanwhile() {
    let mut app = in_general();
    let asked = |effect: &Effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::KeptToDo(number))) => *number,
        _ => panic!("no read of the disk"),
    };
    let first = asked(&app.ask_to_do());
    let second = asked(&app.ask_to_do());
    app.dispatch(Action::ToDo(ToDoInput::TaskTyped("Buy milk".into())));
    let here = app.state.bookmarks.to_do.clone();
    let mut disk = crate::application::ToDo::default();
    disk.later.push(crate::application::Later {
        room: GENERAL.into(),
        reached: None,
        added_at: 1,
    });
    let came = |app: &mut Application, number, kept| {
        app.apply(Event::KeptToDo {
            number,
            kept: Some(kept),
        })
    };
    assert!(came(&mut app, first, disk.clone()).is_empty());
    assert!(!app.state.bookmarks.to_do.is_later(GENERAL));
    // The task isn't in this one, so the disk is read again.
    let effects = came(&mut app, second, disk.clone());
    assert_eq!(app.state.bookmarks.to_do.tasks, here.tasks);
    disk.tasks = here.tasks;
    came(&mut app, asked(&effects[0]), disk);
    assert!(app.state.bookmarks.to_do.is_later(GENERAL));
    assert_eq!(app.state.bookmarks.to_do.tasks.len(), 1);
}

/// What the disk can't give isn't taken for nothing: it's said, and what's
/// here stays, until a read goes well.
#[test]
fn a_failed_read_is_said_until_one_goes_well() {
    let mut app = in_general();
    quietly(&mut app, ToDoInput::TaskTyped("Buy milk".into()));
    let answer = |app: &mut Application, kept| {
        let Effect::Backend(Command::Discord(DiscordCommand::KeptToDo(number))) = app.ask_to_do()
        else {
            panic!("no read of the disk");
        };
        assert!(app.state.bookmarks.to_do.reading());
        app.apply(Event::KeptToDo { number, kept });
    };
    answer(&mut app, None);
    let to_do = &app.state.bookmarks.to_do;
    assert!(to_do.failed() && !to_do.reading() && !to_do.coming());
    assert_eq!(to_do.tasks.len(), 1);
    let read = crate::application::ToDo::default();
    answer(&mut app, Some(read));
    let to_do = &app.state.bookmarks.to_do;
    assert!(!to_do.failed() && to_do.tasks.is_empty());
}

/// With no login to keep it for, a change isn't shown as made.
#[test]
fn a_change_that_isnt_taken_isnt_made() {
    let mut app = in_general();
    refuse_changes(true);
    quietly(&mut app, ToDoInput::TaskTyped("Buy milk".into()));
    assert!(app.state.bookmarks.to_do.tasks.is_empty());
    let said = |app: &mut Application| {
        let notice = app.state.notice.take().expect("a notice");
        assert!(notice.starts_with("That wasn't saved"), "{notice}");
    };
    said(&mut app);
    // Nor are the pins and folders beside the bookmarks.
    app.dispatch(Action::Shelf(ShelfInput::Pin {
        item: "d:103".into(),
        pinned: true,
    }));
    assert!(app.state.pins_for_me(GENERAL).is_empty());
    said(&mut app);
    refuse_changes(false);
    quietly(&mut app, ToDoInput::TaskTyped("Buy milk".into()));
    assert_eq!(app.state.bookmarks.to_do.tasks.len(), 1);
}

/// Another account's lists never show in this one.
#[test]
fn another_account_has_lists_of_its_own() {
    let mut app = in_general();
    quietly(&mut app, ToDoInput::TaskTyped("Buy milk".into()));
    app.state.discord_user = Some("2".into());
    assert!(app.state.to_do_unread());
    app.dispatch(Action::ToDo(ToDoInput::Read { again: false }));
    assert!(app.state.bookmarks.to_do.tasks.is_empty());
}
