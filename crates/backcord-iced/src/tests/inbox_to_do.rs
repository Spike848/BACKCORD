//! The inbox's To do (`inbox_to_do.rs`) and the searches saved in the search
//! box's popout.

use std::sync::Arc;

use backcord_core::{
    application::{Action, ToDoInput},
    chat::{ChatMessage, Event as Core, RequestPreview},
};

use super::{change, header::in_general, preview, shows};
use crate::{
    app::{App, Message},
    inbox_to_do::{self, Event},
    settings::{
        Event as SettingsEvent, PluginGroup, Pref,
        inbox_to_do_page::{self, InboxToDo, Setting},
    },
    window_bar::{self, Tab},
};

const GENERAL: &str = "discord:10:11";

fn turn(app: &mut App, plugin: InboxToDo, on: bool) {
    let _ = app.settings_apply(SettingsEvent::Pref(Pref::InboxToDo(Setting::On(
        plugin, on,
    ))));
}

fn act(app: &mut App, event: Event) {
    let _ = app.update(Message::InboxToDo(event));
}

/// The inbox open on its To do.
fn open(app: &mut App) {
    if app.inbox.is_none() {
        let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    }
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(Tab::ToDo)));
}

/// #general with a message of Sam's.
fn with_message() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_general();
    app.client.apply(Core::Timeline {
        room: GENERAL.into(),
        messages: vec![Arc::new(ChatMessage {
            id: "d:7".into(),
            item: "d:7".into(),
            author: "Sam".into(),
            body: "Bring the ||cake|| tonight".into(),
            ..ChatMessage::default()
        })],
    });
    let _ = app.sync();
    (app, folder)
}

/// Writes #general's draft where there's none, or deletes it.
fn write(app: &mut App, text: &str) {
    app.client.dispatch(Action::ToDo(ToDoInput::Draft {
        room: GENERAL.into(),
        text: text.into(),
    }));
    let _ = app.sync();
}

/// Whether #general's menu has the row `label`.
fn offers(app: &mut App, label: &str) -> bool {
    let at = iced::Point::new(80.0, 120.0);
    let _ = crate::place_menus::open_place_menu(app, GENERAL, at, false);
    crate::menu_folds::unfold_all(app);
    let menu = app.win.menu.take().expect("its menu");
    menu.rows.iter().any(|row| row.label == label)
}

#[test]
fn they_start_off_and_the_tab_comes_with_any() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(shows(&app, "Bookmarks") && !shows(&app, "To do"));
    for plugin in InboxToDo::ALL {
        assert!(!inbox_to_do_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::InboxToDo(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        turn(&mut app, plugin, true);
        assert!(shows(&app, "To do"), "{plugin:?}");
        turn(&mut app, plugin, false);
        assert!(!shows(&app, "To do"), "{plugin:?}");
    }
    turn(&mut app, InboxToDo::Drafts, true);
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert!(inbox_to_do_page::is_on(&kept.prefs, InboxToDo::Drafts));

    // The one that's on is shown, and with it off the inbox goes elsewhere.
    open(&mut app);
    assert!(shows(
        &app,
        "Messages you began and didn't send show up here."
    ));
    turn(&mut app, InboxToDo::Drafts, false);
    let _ = app.sync();
    let tab = app.inbox.as_ref().map(|inbox| inbox.tab);
    assert_eq!(tab, Some(Tab::Unreads));
}

#[test]
fn a_message_becomes_a_task_to_tick() {
    let (mut app, _folder) = with_message();
    turn(&mut app, InboxToDo::Tasks, true);
    let _ = inbox_to_do::choose(&mut app, "d:7".into(), &inbox_to_do::message_row(false).key);
    assert!(app.client.state().bookmarks.to_do.has_task("d:7"));
    open(&mut app);
    // Its spoiler stays hidden, and it says whose it is and where.
    assert!(shows(&app, "Bring the (spoiler) tonight"));
    assert!(shows(&app, "Sam · #general · Test"));

    act(&mut app, Event::Typed("Buy milk".into()));
    act(&mut app, Event::Add);
    assert!(shows(&app, "Buy milk"));
    assert!(!shows(&app, "Clear done"));
    act(&mut app, Event::Tick("d:7".into(), true));
    assert!(shows(&app, "Done") && shows(&app, "Clear done"));

    // Written anew: Escape leaves it as it was, Enter takes it.
    let id = app.client.state().bookmarks.to_do.tasks[1].id.clone();
    let escape = Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        iced::keyboard::Modifiers::default(),
    );
    act(&mut app, Event::Edit(id.clone()));
    act(&mut app, Event::EditText("Buy bread".into()));
    let _ = app.update(escape);
    assert!(app.inbox.is_some(), "the inbox stays");
    assert!(shows(&app, "Buy milk"));
    act(&mut app, Event::Edit(id.clone()));
    act(&mut app, Event::EditText("Buy bread".into()));
    act(&mut app, Event::EditDone);
    assert!(shows(&app, "Buy bread"));

    act(&mut app, Event::ClearDone);
    assert!(!shows(&app, "Bring the (spoiler) tonight"));
    act(&mut app, Event::Remove(id));
    assert!(shows(
        &app,
        "Right-click a message and pick Make a task, or write one above."
    ));
}

#[test]
fn a_chat_waits_to_be_read_later() {
    let (mut app, _folder) = with_message();
    assert!(!offers(&mut app, "Read later"), "off");
    turn(&mut app, InboxToDo::ReadLater, true);
    assert!(offers(&mut app, "Read later"));
    act(&mut app, Event::Later(GENERAL.into(), true));
    assert!(offers(&mut app, "Remove from Read later"));
    // What's on screen is noted, and kept once the chat is left.
    let _ = app.update(Message::Nothing);
    // BACKCORD's end would keep it too.
    let waits = inbox_to_do::pending(None);
    assert_eq!(waits, Some((GENERAL.into(), "d:7".into())));
    inbox_to_do::pending(waits);
    app.client.app.state.selected = None;
    let _ = app.update(Message::Nothing);
    assert_eq!(inbox_to_do::pending(None), None);
    let later = app.client.state().bookmarks.to_do.later.clone();
    assert_eq!(later[0].reached.as_deref(), Some("d:7"));

    open(&mut app);
    assert!(shows(&app, "#general · Test") && shows(&app, "Continue"));
    act(&mut app, Event::Continue(GENERAL.into()));
    assert!(app.inbox.is_none());
    assert_eq!(app.client.state().selected.as_deref(), Some(GENERAL));
    act(&mut app, Event::Later(GENERAL.into(), false));
    assert!(app.client.state().bookmarks.to_do.later.is_empty());
}

#[test]
fn a_draft_deleted_comes_back_with_undo() {
    let (mut app, _folder) = in_general();
    turn(&mut app, InboxToDo::Drafts, true);
    write(&mut app, "See you\nthere");
    open(&mut app);
    assert!(shows(&app, "See you there"));
    act(&mut app, Event::DeleteDraft(GENERAL.into()));
    assert!(shows(&app, "Draft deleted.") && !shows(&app, "See you there"));
    act(&mut app, Event::UndoDraft);
    assert!(shows(&app, "See you there") && !shows(&app, "Draft deleted."));

    // Another list shown and the inbox closed meanwhile, it still comes back.
    act(&mut app, Event::DeleteDraft(GENERAL.into()));
    turn(&mut app, InboxToDo::Tasks, true);
    act(&mut app, Event::Show(InboxToDo::Tasks));
    app.inbox = None;
    open(&mut app);
    act(&mut app, Event::Show(InboxToDo::Drafts));
    assert!(shows(&app, "Draft deleted."));
    // Something written there since stays, and the one deleted waits.
    write(&mut app, "Later");
    assert!(!shows(&app, "Draft deleted."));
    act(&mut app, Event::UndoDraft);
    assert_eq!(app.client.state().draft_in(GENERAL), "Later");
    act(&mut app, Event::DeleteDraft(GENERAL.into()));
    act(&mut app, Event::UndoDraft);
    assert_eq!(app.client.state().draft_in(GENERAL), "Later");
    write(&mut app, "");
    act(&mut app, Event::UndoDraft);
    assert_eq!(app.client.state().draft_in(GENERAL), "See you\nthere");
    assert!(app.deleted_drafts.is_empty());

    // The next account hears nothing of them.
    act(&mut app, Event::DeleteDraft(GENERAL.into()));
    inbox_to_do::pending(Some((GENERAL.into(), "d:7".into())));
    app.account_left();
    assert!(app.deleted_drafts.is_empty());
    assert_eq!(inbox_to_do::pending(None), None);
}

/// Password Protect's places are in none of the lists.
#[test]
fn a_locked_chat_stays_out_of_the_lists() {
    let (mut app, _folder) = with_message();
    for plugin in [InboxToDo::ReadLater, InboxToDo::Tasks, InboxToDo::Drafts] {
        turn(&mut app, plugin, true);
    }
    act(&mut app, Event::Later(GENERAL.into(), true));
    let _ = inbox_to_do::choose(&mut app, "d:7".into(), &inbox_to_do::message_row(false).key);
    write(&mut app, "See you there");
    open(&mut app);
    act(&mut app, Event::Typed("Buy milk".into()));
    act(&mut app, Event::Add);
    let lists = [
        (InboxToDo::ReadLater, "#general · Test"),
        (InboxToDo::Tasks, "Bring the (spoiler) tonight"),
        (InboxToDo::Drafts, "#general · Test"),
    ];
    for (list, words) in lists {
        act(&mut app, Event::Show(list));
        assert!(shows(&app, words), "{list:?}");
    }
    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "11".into());
    for (list, words) in lists {
        act(&mut app, Event::Show(list));
        assert!(!shows(&app, words), "{list:?}");
    }
    // A task of one's own is of no chat.
    act(&mut app, Event::Show(InboxToDo::Tasks));
    assert!(shows(&app, "Buy milk"));
    app.layout.prefs.look_on.remove("password_protect");
}

/// A task there's no room for stays in its field.
#[test]
fn a_task_too_many_stays_typed() {
    let (mut app, _folder) = preview();
    turn(&mut app, InboxToDo::Tasks, true);
    open(&mut app);
    for number in 0..500 {
        let typed = ToDoInput::TaskTyped(format!("Task {number}"));
        app.client.dispatch(Action::ToDo(typed));
    }
    act(&mut app, Event::Typed("One more".into()));
    act(&mut app, Event::Add);
    assert!(shows(&app, "One more"));
    assert_eq!(app.client.state().bookmarks.to_do.tasks.len(), 500);
}

#[test]
fn whoever_waits_shows_until_no_reply_is_needed() {
    let (mut app, _folder) = preview();
    turn(&mut app, InboxToDo::Waiting, true);
    let mut waits = String::new();
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            let alone = room.direct && room.person.is_some() && !room.request;
            room.preview = (alone && waits.is_empty()).then(|| {
                waits.clone_from(&room.id);
                Box::new(RequestPreview {
                    text: "Are you there?".into(),
                    emoji: vec![],
                    files: 0,
                    at: backcord_core::clock::now_ms() - 2 * 3_600_000 - 30_000,
                    own: false,
                })
            });
        }
    });
    open(&mut app);
    assert!(shows(&app, "2h 00m · Are you there?"));
    app.stream_proof.active = true;
    assert!(shows(&app, "Hidden by Stream Proof."));
    app.stream_proof.active = false;
    act(&mut app, Event::NoReply(waits));
    assert!(shows(&app, "Nobody is waiting for your answer."));
    turn(&mut app, InboxToDo::Waiting, false);
}

#[test]
fn a_search_is_saved_named_and_searched_again() {
    use crate::search_popout::PopoutEvent;
    let (mut app, _folder) = in_general();
    let place = app.client.state().search_place().expect("a place");
    let popout = |event| Message::Search(crate::search::Event::Popout(event));
    let _ = app.update(popout(PopoutEvent::Save {
        place: place.clone(),
        text: "tickets".into(),
        saved: true,
    }));
    app.searching.focused = true;
    // The popout opens under the box once the box was drawn.
    {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let _ = super::drawn(&mut ui);
    }
    assert!(shows(&app, "Saved"));

    let _ = app.update(popout(PopoutEvent::Rename {
        place: place.clone(),
        text: "tickets".into(),
        name: String::new(),
    }));
    // The box lets go of the keys, which the name has.
    app.searching.focused = false;
    let _ = app.update(popout(PopoutEvent::Name("Concerts".into())));
    assert!(crate::search_popout::open(&app.searching));
    let _ = app.update(popout(PopoutEvent::Named));
    app.searching.focused = true;
    assert!(shows(&app, "Concerts") && shows(&app, "tickets"));

    // The history's trash leaves it.
    let _ = app.update(popout(PopoutEvent::ClearHistory));
    assert!(app.client.state().bookmarks.to_do.saved(&place, "tickets"));

    let shown = crate::search_popout::shown(&app.searching, app.client.state(), &[]);
    let Some(crate::search_popout::Shown::Rows(groups)) = shown else {
        panic!("the popout's rows");
    };
    let saved = groups
        .iter()
        .flat_map(|group| &group.rows)
        .position(|row| matches!(row, crate::search_popout::Row::Saved(_)))
        .expect("its row");
    let _ = app.update(popout(PopoutEvent::Pick(saved)));
    let search = app.client.state().search.as_ref();
    assert_eq!(search.map(|search| search.query.as_str()), Some("tickets"));

    app.client.dispatch(Action::ToDo(ToDoInput::RemoveSearch {
        place: place.clone(),
        text: "tickets".into(),
    }));
    assert!(!app.client.state().bookmarks.to_do.saved(&place, "tickets"));
}

/// A task made from a message's menu and a chat put off to read later are
/// told of with a card that opens their list; none while To do is open.
#[test]
fn what_goes_to_the_to_do_is_told_with_a_card_that_opens_it() {
    let (mut app, _folder) = with_message();
    turn(&mut app, InboxToDo::Tasks, true);
    turn(&mut app, InboxToDo::ReadLater, true);
    let make = inbox_to_do::message_row(false).key;
    let _ = inbox_to_do::choose(&mut app, "d:7".into(), &make);
    assert!(shows(&app, "Added to To do") && shows(&app, "Tasks"));
    super::interact(&mut app, |ui| {
        let _ = ui.click("Open").expect("its button");
    });
    let tab = app.inbox.as_ref().map(|inbox| inbox.tab);
    assert_eq!(tab, Some(Tab::ToDo));
    assert!(shows(&app, "Bring the (spoiler) tonight"), "on its list");
    assert!(!app.shell.notices.tells_to_do(), "the card goes");

    // To do shows it already.
    act(&mut app, Event::Later(GENERAL.into(), true));
    assert!(!app.shell.notices.tells_to_do());
    app.inbox = None;
    // Taken off, nothing is told; put back, it is.
    act(&mut app, Event::Later(GENERAL.into(), false));
    assert!(!app.shell.notices.tells_to_do());
    act(&mut app, Event::Later(GENERAL.into(), true));
    assert!(app.shell.notices.tells_to_do());
    // The same with the inbox opened by hand.
    open(&mut app);
    assert!(!app.shell.notices.tells_to_do());
}

/// #general's server with an event under way and one two days off, a
/// reminder due, one due in two days, and a message scheduled for now.
fn with_today() -> (App, tempfile::TempDir) {
    use backcord_core::{
        application::ScheduledMessage,
        chat::{Bookmark, InboxMessage, ServerEvent},
        clock,
    };
    const DAY: u64 = 86_400_000;
    let (mut app, folder) = in_general();
    let now = clock::now_ms();
    let event = |id: &str, name: &str, active| ServerEvent {
        id: id.into(),
        name: name.into(),
        start: i64::try_from((now + 2 * DAY) / 1000).expect("a time"),
        active,
        ..ServerEvent::default()
    };
    let reminder = |item: &str, words: &str, due| Bookmark {
        room: GENERAL.into(),
        item: item.into(),
        saved_at: 1,
        due_at: Some(due),
        message: Some(InboxMessage {
            id: item.into(),
            room: GENERAL.into(),
            text: words.into(),
            ..InboxMessage::default()
        }),
    };
    change(&mut app, |state| {
        let server = state.servers.iter_mut().find(|one| one.id == "discord:10");
        Arc::make_mut(server.expect("its server")).events =
            vec![event("901", "Picnic", true), event("902", "Quiz", false)];
        state.bookmarks.list = vec![
            reminder("d:7", "Call the bakery", now),
            reminder("d:8", "Renew the pass", now + 2 * DAY),
        ];
        state.scheduled.list = vec![ScheduledMessage {
            id: 1,
            room: GENERAL.into(),
            place: "general".into(),
            text: "Good morning".into(),
            wired: None,
            silent: false,
            due_ms: now,
            maybe_sent: false,
        }];
    });
    app.layout.prefs.scheduled_messages = Some(true);
    turn(&mut app, InboxToDo::Today, true);
    open(&mut app);
    (app, folder)
}

#[test]
fn today_lists_what_the_day_has_and_nothing_of_the_next() {
    use backcord_core::{
        application::{Birthday, ShelfInput},
        calendar,
    };
    let (mut app, _folder) = with_today();
    for words in ["Picnic", "Call the bakery", "Good morning"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Quiz") && !shows(&app, "Renew the pass"));
    assert!(!shows(&app, "Birthdays") && !shows(&app, "Tasks"));
    app.layout.prefs.scheduled_messages = Some(false);
    assert!(!shows(&app, "Good morning"), "only while they're on");

    // A birthday and a task, with the rest gone.
    change(&mut app, |state| {
        for server in &mut state.servers {
            Arc::make_mut(server).events.clear();
        }
        state.bookmarks.list.clear();
    });
    let nothing = "Nothing for today. Your servers' events, reminders, scheduled messages, birthdays and tasks show up here on their day.";
    assert!(shows(&app, nothing));
    let written = calendar::now().date().format("%d/%m").to_string();
    app.client.dispatch(Action::Shelf(ShelfInput::Birthday {
        user: "77001".into(),
        day: Birthday::parse(&written),
    }));
    app.client
        .dispatch(Action::ToDo(ToDoInput::TaskTyped("Buy milk".into())));
    assert!(shows(&app, nothing), "each with its own plug-in");
    app.layout
        .prefs
        .people_plus
        .insert("birthdays".into(), true);
    app.layout.prefs.mi1_on.insert("message_tasks".into(), true);
    assert!(shows(&app, "77001") && shows(&app, "Birthday"));
    assert!(shows(&app, "Buy milk"));
    super::interact(&mut app, |ui| {
        let _ = ui.click("Buy milk").expect("the task");
    });
    assert!(shows(&app, "Add"), "it opens among the tasks");
}

#[test]
fn a_row_of_today_opens_its_thing() {
    let (mut app, _folder) = with_today();
    let click = |app: &mut App, words: &'static str| {
        if app.inbox.is_none() {
            open(app);
        }
        super::interact(app, |ui| {
            let _ = ui.click(words).expect("its row");
        });
        assert!(app.inbox.is_none(), "{words}: the inbox closes");
    };
    click(&mut app, "Picnic");
    let dialog = app.client.state().events_dialog.as_ref();
    assert_eq!(
        dialog.map(|dialog| dialog.server.as_str()),
        Some("discord:10")
    );
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        iced::keyboard::Modifiers::default(),
    ));
    click(&mut app, "Good morning");
    let dialog = app.client.state().scheduled.dialog.as_ref();
    assert_eq!(dialog.and_then(|dialog| dialog.editing), Some(1));
}

/// Password Protect's places stay out of today too.
#[test]
fn a_locked_server_has_nothing_today() {
    let (mut app, _folder) = with_today();
    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "10".into());
    for words in ["Picnic", "Call the bakery", "Good morning"] {
        assert!(!shows(&app, words), "{words}");
    }
    app.layout.prefs.look_on.remove("password_protect");
}

/// Under Stream Proof each list of messages is hidden, as To Do's are.
#[test]
fn the_inboxs_messages_hide_under_stream_proof() {
    use crate::window_bar::{Event, Tab};
    let (mut app, _folder) = preview();
    open(&mut app);
    app.stream_proof.active = true;
    for tab in [Tab::Unreads, Tab::Mentions, Tab::Bookmarks, Tab::ForYou] {
        let _ = app.update(Message::Bar(Event::InboxTab(tab)));
        assert!(shows(&app, "Hidden by Stream Proof."), "{tab:?}");
    }
    let _ = app.update(Message::Bar(Event::InboxTab(Tab::FriendAlerts)));
    assert!(!shows(&app, "Hidden by Stream Proof."));
}
