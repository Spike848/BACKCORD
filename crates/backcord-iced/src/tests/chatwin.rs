//! Pop Out Chat: Open in New Window in the menus, the keys with a click,
//! the windows opened again at the start, and what a chat window shows,
//! keeps and leaves alone.

use iced::{Point, Size, keyboard::Modifiers};

use super::{preview, shows, start};
use crate::{
    app::{App, Message},
    chatwin::{self, Event, Kept, Place, SPAWNED},
};

const LABEL: &str = "Open in New Window";

/// Turns the plug-in on as its card in Plugins does.
fn turn_on(app: &mut App) {
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let card = crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .find(|switch| switch.name == "Pop Out Chat")
        .expect("its card");
    assert!(!card.on, "off until turned on");
    assert!(crate::settings::PluginGroup::of(&card.flip).is_some());
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(card.flip)));
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        Modifiers::empty(),
    ));
    assert!(!app.win.settings.is_open(), "Settings closed");
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    serde_json::from_slice(&std::fs::read(folder.path().join("layout.json")).expect("the layout"))
        .expect("JSON")
}

/// A server's text channel in the preview, and another: their ids and names.
fn channels(app: &App) -> [(String, String); 2] {
    let mut texts = app
        .client
        .state()
        .rooms
        .iter()
        .filter(|room| room.has_text() && !room.direct)
        .map(|room| (room.id.clone(), room.name.clone()));
    [
        texts.next().expect("a channel"),
        texts.next().expect("another"),
    ]
}

fn menu_labels(app: &mut App, room: &str) -> Vec<String> {
    let _ = crate::place_menus::open_place_menu(app, room, Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(app);
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

fn asked() -> Vec<String> {
    SPAWNED.with_borrow(|spawned| spawned.iter().map(|(_, room, _)| room.clone()).collect())
}

fn alert(room: &str, call: bool) -> backcord_core::chat::Alert {
    backcord_core::chat::Alert {
        room: room.into(),
        title: "Riley".into(),
        body: "Are you coming tonight?".into(),
        picture: None,
        call,
        mention: false,
        relationship: false,
        friend: None,
        event: false,
        notice: None,
        english_body: false,
    }
}

#[test]
fn open_in_new_window_is_in_a_conversations_menu_with_the_plugin_on() {
    let (mut app, folder) = preview();
    let [(room, _), _] = channels(&app);
    assert!(!menu_labels(&mut app, &room).iter().any(|row| row == LABEL));
    turn_on(&mut app);
    assert_eq!(stored(&folder)["chatwin"], serde_json::json!(true));
    let labels = menu_labels(&mut app, &room);
    let at = labels.iter().position(|row| row == LABEL).expect("its row");
    assert_eq!(at, 0, "first, where the preview has no tabs");
    let front = app.client.state().selected.clone();
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(asked(), std::slice::from_ref(&room));
    SPAWNED.with_borrow(|spawned| {
        assert_eq!(spawned[0].0, folder.path(), "on this folder");
        assert!(spawned[0].2, "the preview's opens the preview");
    });
    assert_eq!(app.client.state().selected, front, "the main window stays");
    assert_eq!(
        chatwin::read_kept(folder.path()).open,
        std::slice::from_ref(&room)
    );
    // Asked for again, the one open comes forward: no second window.
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    assert_eq!(asked().len(), 1);
    // What's read in it in front neither sounds nor notifies here; a call
    // still rings.
    assert!(!chatwin::hushes(&alert(&room, false)));
    chatwin::set_focused(&room, true);
    assert!(chatwin::hushes(&alert(&room, false)));
    assert!(!chatwin::hushes(&alert(&room, true)));
    assert!(!chatwin::hushes(&alert("riley", false)));
    // The header's button opens the conversation on screen.
    assert!(
        chatwin::header_button(&app.layout.prefs, Some("riley"))
            .is_some_and(|(_, label, ..)| label == LABEL)
    );
    // What isn't a conversation has none.
    let _ = app.update(Message::ChatWin(Event::Open("nowhere".into())));
    assert_eq!(asked().len(), 1);
}

/// App Lock's Lock Now and its password go to the chat windows, and one
/// that hears it locks with a title that names nobody.
#[test]
fn app_lock_locks_and_opens_the_chat_windows_with_the_main_one() {
    use crate::app_lock::Event as Lock;
    let (mut app, _folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    app.layout.prefs.app_lock = Some(true);
    let hash = backcord_core::security::lock_hash("open sesame").expect("a hash");
    app.layout.prefs.app_lock_password_hash = Some(hash.clone());
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    let _ = app.update(Message::AppLock(Lock::LockNow));
    let _ = app.update(Message::AppLock(Lock::Typed("open sesame".into())));
    let _ = app.update(Message::AppLock(Lock::Unlock));
    let after = crate::app_lock::AFTER_DEFAULT;
    chatwin::TOLD.with_borrow(|told| {
        assert_eq!(*told, [format!("lock {after} {hash}"), "unlock".to_owned()]);
    });
    // The chat window's side, with no App Lock in its own settings.
    chatwin::set_child(Some(&room));
    app.layout.prefs.app_lock = None;
    app.layout.prefs.app_lock_password_hash = None;
    let _ = app.update(Message::ChatWin(Event::Lock {
        idle: false,
        after,
        hash,
    }));
    assert!(app.lock.locked);
    assert_eq!(app.title(iced::window::Id::unique()), "BACKCORD");
    let _ = app.update(Message::ChatWin(Event::Unlock));
    assert!(!app.lock.locked);
    chatwin::set_child(None);
}

/// A chat window went on showing its messages to who watched the main one's
/// stream: Stream Proof reaches it, as it opens and as it changes.
#[test]
fn stream_proof_reaches_the_chat_windows() {
    use crate::stream_proof::Event as Proof;
    let (mut app, _folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    let told = || {
        chatwin::TOLD.with_borrow_mut(|told| {
            let last = told
                .iter()
                .rfind(|line| line.starts_with("proof "))
                .cloned();
            told.clear();
            last
        })
    };
    assert!(told().is_some_and(|line| line.contains(r#""active":false"#)));
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    let on = told().expect("told as it changes");
    assert!(on.contains(r#""active":true"#), "{on}");
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    // The chat window's side.
    chatwin::set_child(Some(&room));
    let _ = app.update(Message::ChatWin(chatwin::heard(&on).expect("read")));
    assert!(app.stream_proof.active && app.stream_hidden());
    chatwin::set_child(None);
}

/// A share started in a chat window hides the main window's chats too, which
/// says so once they are, and come back once it's over or the window is gone.
#[test]
fn a_chat_window_that_shares_has_the_main_one_hide_first() {
    use crate::stream_proof::Event as Proof;
    use backcord_core::{stream_worker::Source, voice::Command};
    const SETTLED: std::time::Duration = std::time::Duration::from_millis(110);
    let look = |app: &mut App| {
        let _ = app.update(Message::StreamProof(Proof::Look));
    };
    let shown = |app: &mut App| {
        let window = app.shell.window.expect("its window");
        iced_runtime::work::presented(window, std::time::Instant::now());
        look(app);
        std::thread::sleep(SETTLED);
        look(app);
    };
    let (mut main, _folder) = preview();
    let (mut chat, _other) = preview();
    main.layout.prefs.chatwin = Some(true);
    let [(room, _), _] = channels(&main);
    let _ = main.update(Message::ChatWin(Event::Open(room.clone())));
    let hears = |main: &mut App| {
        chatwin::set_child(None);
        chatwin::hear_asked();
        let _ = main.update(Message::ChatWin(Event::SaidLeft));
    };
    let shares = |chat: &mut App| {
        chatwin::set_child(Some(&room));
        chat.stream_proof.above = true;
        let _ = chat.share_hidden(Command::SwitchLive, Some(Source::Screen));
        shown(chat);
    };
    shares(&mut chat);
    assert!(
        chat.share_waits().is_some(),
        "the main window didn't answer"
    );
    hears(&mut main);
    assert!(main.stream_hidden() && !main.stream_proof.active);

    // It answers once its own and its chat windows' are hidden.
    let answer = || {
        let told = chatwin::TOLD.take();
        told.into_iter().rfind(|line| line.starts_with("hidden "))
    };
    shown(&mut main);
    assert_eq!(answer(), None, "a chat window didn't hide them yet");
    chatwin::set_child(Some(&room));
    chatwin::say_covered(main.proof_told().turn);
    hears(&mut main);
    shown(&mut main);
    let answer = answer().expect("all are hidden");
    chatwin::set_child(Some(&room));
    let _ = chat.update(Message::ChatWin(chatwin::heard("hidden 1").expect("read")));
    shown(&mut chat);
    assert!(chat.share_waits().is_some(), "an earlier time");
    let _ = chat.update(Message::ChatWin(chatwin::heard(&answer).expect("read")));
    look(&mut chat);
    std::thread::sleep(SETTLED);
    look(&mut chat);
    assert!(chat.share_waits().is_none());
    look(&mut chat);
    hears(&mut main);
    assert!(!main.stream_hidden(), "nothing is shared any more");

    // Turned off by hand in the main window, they stay readable.
    shares(&mut chat);
    hears(&mut main);
    assert!(main.stream_hidden());
    let _ = main.update(Message::StreamProof(Proof::Toggle));
    assert!(!main.stream_hidden());
    hears(&mut main);
    assert!(!main.stream_hidden(), "the same share");
    shares(&mut chat);
    hears(&mut main);
    assert!(main.stream_hidden(), "another one");
    chatwin::end_by_hand(&room);
    let _ = main.update(Message::Nothing);
    assert!(!main.stream_hidden(), "its window is gone");
    chatwin::set_child(None);
}

/// A chat window kept App Lock as it was when it opened: it refused the new
/// password, and went on locking once App Lock was turned off.
#[test]
fn app_locks_settings_changed_later_reach_the_chat_windows() {
    use crate::{
        app_lock::{Event as Lock, armed},
        settings::{Event as Settings, Pref, Section},
    };
    let (mut app, _folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    app.layout.prefs.app_lock = Some(true);
    let first = backcord_core::security::lock_hash("open sesame");
    app.layout.prefs.app_lock_password_hash.clone_from(&first);
    let told = || -> Vec<String> {
        chatwin::TOLD
            .take()
            .into_iter()
            .filter(|line| line.starts_with("lockset "))
            .collect()
    };
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    assert!(!told().is_empty(), "as it opens");
    let _ = app.update(Message::Nothing);
    assert!(told().is_empty(), "nothing changed");
    // Nothing that could open them goes while the main window is locked.
    app.lock.locked = true;
    app.layout.prefs.app_lock = Some(false);
    let _ = app.update(Message::Nothing);
    assert!(told().is_empty(), "locked");
    app.layout.prefs.app_lock = Some(true);
    app.lock.locked = false;

    let _ = app.update(Message::Settings(Settings::Open(Section::Security)));
    let write = |app: &mut App, password: &str| {
        let _ = app.update(Message::AppLock(Lock::CurrentPassword(password.into())));
    };
    write(&mut app, "open sesame");
    let _ = app.update(Message::AppLock(Lock::NewPassword("another one".into())));
    let _ = app.update(Message::AppLock(Lock::SetPassword));
    let second = app.layout.prefs.app_lock_password_hash.clone();
    assert_ne!(second, first);
    let lines = told();
    assert_eq!(lines.len(), 1, "the new password");
    assert!(lines[0].contains(second.as_deref().expect("a hash")));
    let _ = app.update(Message::Settings(Settings::Pref(Pref::AppLockAfter(0))));
    let lines = told();
    assert_eq!(lines.len(), 1, "the new time");
    assert!(lines[0].contains("\"after\":0"));
    write(&mut app, "another one");
    let _ = app.update(Message::AppLock(Lock::TurnOff));
    let lines = told();
    assert_eq!(lines.len(), 1, "turned off");
    assert!(lines[0].contains("\"on\":false"));

    // The chat window's side: locked with the first password.
    chatwin::set_child(Some(&room));
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = first;
    let _ = app.update(Message::AppLock(Lock::LockNow));
    let set = |on, hash| {
        let after = None;
        Message::ChatWin(Event::LockSet(chatwin::LockSet { on, after, hash }))
    };
    let open_with = |app: &mut App, password: &str| {
        let _ = app.update(Message::AppLock(Lock::Typed(password.into())));
        let _ = app.update(Message::AppLock(Lock::Unlock));
    };
    let _ = app.update(set(true, second));
    assert!(app.lock.locked, "a new password opens nothing");
    // One that comes without a password takes none away.
    let _ = app.update(set(true, None));
    assert!(app.lock.locked && armed(&app.layout.prefs));
    open_with(&mut app, "open sesame");
    assert!(app.lock.locked, "the one before");
    open_with(&mut app, "another one");
    assert!(!app.lock.locked);
    let _ = app.update(Message::AppLock(Lock::LockNow));
    assert!(app.lock.locked);
    let _ = app.update(set(false, None));
    assert!(!app.lock.locked && !armed(&app.layout.prefs));
    let _ = app.update(Message::AppLock(Lock::LockNow));
    assert!(!app.lock.locked, "it locks no more");
    chatwin::set_child(None);
}

/// With App Lock on, each chat window asked for the password again though
/// the main window was open. One opened as BACKCORD starts locked still
/// waits for it, and a lock right after the word shuts it.
#[test]
fn a_chat_window_opens_unlocked_only_beside_an_unlocked_main_one() {
    use crate::app_lock::Event as Lock;
    let unlocks =
        || chatwin::TOLD.with_borrow(|told| told.iter().filter(|line| *line == "unlock").count());
    let hash = backcord_core::security::lock_hash("open sesame").expect("a hash");
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    write_json(
        &folder,
        "layout.json",
        &serde_json::json!({
            "chatwin": true,
            "chatwin_restore": true,
            "app_lock": true,
            "app_lock_password_hash": hash,
        }),
    );
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({"open": ["riley"]}),
    );
    let mut app = start(&folder, true);
    let _ = app.sync();
    assert!(app.lock.locked);
    assert_eq!(asked(), ["riley"]);
    assert_eq!(unlocks(), 0, "the main window is locked");
    let _ = app.update(Message::AppLock(Lock::Typed("open sesame".into())));
    let _ = app.update(Message::AppLock(Lock::Unlock));
    assert_eq!(unlocks(), 1, "with the main window");
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    assert_eq!(asked().len(), 2);
    assert_eq!(unlocks(), 2, "the one just opened");
    let _ = app.update(Message::AppLock(Lock::LockNow));
    chatwin::TOLD.with_borrow(|told| {
        assert!(told.last().is_some_and(|line| line.starts_with("lock ")));
    });

    // The chat window's side: shut until the word comes.
    chatwin::set_child(Some(&room));
    let mut app = start(&folder, true);
    assert!(app.lock.locked);
    let _ = app.update(Message::ChatWin(Event::Unlock));
    assert!(!app.lock.locked);
    let _ = app.update(Message::ChatWin(Event::Lock {
        idle: false,
        after: crate::app_lock::AFTER_DEFAULT,
        hash,
    }));
    assert!(app.lock.locked);
    chatwin::set_child(None);
}

/// A chat window in front, but locked or showing another conversation, still
/// hushed its own in the main window: its messages told nowhere. Asked for
/// again, it came forward with the other one.
#[test]
fn a_chat_window_hushes_only_what_is_read_in_it_and_comes_back_to_its_own() {
    use crate::composer::{self, Writing};
    let said = || -> Vec<String> {
        chatwin::SAID
            .take()
            .into_iter()
            .filter(|line| line.starts_with("focus "))
            .collect()
    };
    let (mut app, _folder) = preview();
    let [(room, _), (other, _)] = channels(&app);
    chatwin::set_child(Some(&room));
    chatwin::SAID.with_borrow_mut(Vec::clear);
    let _ = app.update(Message::ChatWin(Event::Show));
    assert_eq!(said(), ["focus 1"]);
    let hash = backcord_core::security::lock_hash("open sesame").expect("a hash");
    let _ = app.update(Message::ChatWin(Event::Lock {
        idle: false,
        after: crate::app_lock::AFTER_DEFAULT,
        hash,
    }));
    assert_eq!(said(), ["focus 0"], "locked");
    let _ = app.update(Message::ChatWin(Event::Unlock));
    assert_eq!(said(), ["focus 1"]);

    let open = |app: &mut App, room: &str| {
        app.client
            .dispatch(backcord_core::application::Action::OpenChat(room.into()));
        let _ = app.sync();
    };
    open(&mut app, &other);
    assert_eq!(app.client.state().selected.as_ref(), Some(&other));
    assert_eq!(said(), ["focus 0"], "another conversation");
    composer::replace_text(&mut app, Writing::Draft, "for the other".into(), 13);
    let _ = app.update(Message::ChatWin(Event::Front));
    assert_eq!(app.client.state().selected.as_ref(), Some(&room));
    assert_eq!(said(), ["focus 1"]);
    // What was being written stays where it was written.
    assert_ne!(app.client.state().draft(), "for the other");
    assert_ne!(app.composer.draft.text(), "for the other");
    open(&mut app, &other);
    assert_eq!(app.client.state().draft(), "for the other");
    assert_eq!(app.composer.draft.text(), "for the other");
    chatwin::set_child(None);
}

/// What's kept of its conversation shows before Discord answered, with none
/// of the messages that come meanwhile: the main window tells of those.
#[test]
fn a_chat_window_hushes_nothing_before_its_account_is_there() {
    let focus = || -> Vec<String> {
        let mut said = chatwin::SAID.take();
        said.retain(|line| line.starts_with("focus "));
        said
    };
    let (mut app, _folder) = preview();
    let [(room, _), _] = channels(&app);
    app.client
        .dispatch(backcord_core::application::Action::OpenChat(room.clone()));
    chatwin::set_child(Some(&room));
    focus();
    chatwin::tell_main(&app);
    assert!(focus().is_empty(), "open, but not connected");
    // Then it's told, and what's open isn't opened again.
    let version = app.client.state().selection_version;
    let _ = app.update(Message::ChatWin(Event::Show));
    assert_eq!(focus(), ["focus 1"]);
    assert_eq!(app.client.state().selected.as_ref(), Some(&room));
    assert_eq!(app.client.state().selection_version, version);
    chatwin::set_child(None);
}

/// The per-game settings of a call in a chat window go by the games the main
/// window finds: each window hears them as it opens and as they change.
/// Only the first chat window heard of the games as it opened: a call in the
/// next one went without its game's settings until something else changed.
#[test]
fn each_chat_window_hears_which_games_run_as_it_opens() {
    use backcord_core::backcord_discord::own_activity::Running;
    let told = || {
        let told = chatwin::TOLD.take();
        told.iter()
            .filter(|line| line.starts_with("games "))
            .count()
    };
    let (mut app, _folder) = preview();
    turn_on(&mut app);
    let [(room, _), (other, _)] = channels(&app);
    chatwin::RUNNING.with(|running| {
        running.send_modify(|now| {
            *now = Running {
                session: 1,
                games: vec!["Chess".to_owned()].into(),
                looked: true,
            };
        });
    });
    let _ = app.update(Message::ChatWin(Event::Open(room)));
    assert_eq!(told(), 1, "the first");
    let _ = app.update(Message::ChatWin(Event::Open(other)));
    // `TOLD` has a line for each window it's written to.
    assert_eq!(told(), 2, "the next, and the first again");
    let _ = app.update(Message::Nothing);
    assert_eq!(told(), 0, "nothing changed");
}

#[test]
fn the_chat_windows_hear_which_games_run() {
    use backcord_core::backcord_discord::own_activity::Running;
    let running = |session, games: &[&str], looked| Running {
        session,
        games: games.iter().map(|game| (*game).to_owned()).collect(),
        looked,
    };
    let told = || -> Vec<String> {
        let mut told = chatwin::TOLD.take();
        told.retain(|line| line.starts_with("games "));
        told
    };
    let (mut app, _folder) = preview();
    turn_on(&mut app);
    let [(room, _), (other, _)] = channels(&app);
    let chess = running(1, &["Chess", "Say \"hi\"\n"], true);
    chatwin::tell_games(&chess);
    assert!(told().is_empty(), "no chat window");
    let _ = app.update(Message::ChatWin(Event::Open(room)));
    chatwin::tell_games(&running(0, &[], false));
    assert!(told().is_empty(), "no session yet");
    chatwin::tell_games(&running(1, &[], false));
    chatwin::tell_games(&chess);
    chatwin::tell_games(&chess);
    let lines = told();
    assert_eq!(lines.len(), 2, "once a change: {lines:?}");
    assert!(lines.iter().all(|line| line.lines().count() == 1));
    let heard = |line: &str| match chatwin::heard(line) {
        Some(Event::Games(games, looked)) => (games, looked),
        other => panic!("{other:?}"),
    };
    assert_eq!(heard(&lines[0]), (vec![], false), "it hasn't looked yet");
    assert_eq!(heard(&lines[1]), (chess.games.to_vec(), true));
    // One opened later hears what the first did, which hears it again:
    // `TOLD` has a line for each window it's written to.
    let _ = app.update(Message::ChatWin(Event::Open(other)));
    told();
    chatwin::tell_games(&chess);
    assert_eq!(told(), [lines[1].clone(), lines[1].clone()]);
    // A line cut short changes nothing.
    assert!(chatwin::heard("games [[\"Che").is_none());
    // A chat window tells nobody.
    chatwin::set_child(Some("riley"));
    chatwin::tell_games(&running(2, &[], true));
    assert!(told().is_empty());
    chatwin::set_child(None);
}

/// An update that was ready ended BACKCORD, and with it a call in a chat
/// window.
#[test]
fn an_update_waits_for_a_chat_windows_call() {
    let (mut app, _folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    assert!(!crate::updates::waits_for_call(&mut app), "no call");
    chatwin::set_calling(&room, true);
    assert!(crate::updates::waits_for_call(&mut app));
    let _ = app.update(Message::Nothing);
    assert!(app.update_waits, "still in the call");
    chatwin::set_calling(&room, false);
    let _ = app.update(Message::Nothing);
    assert!(!app.update_waits, "it goes on");

    // The chat window's side.
    chatwin::set_child(Some(&room));
    chatwin::SAID.with_borrow_mut(Vec::clear);
    let calls = || -> Vec<bool> {
        chatwin::SAID
            .take()
            .iter()
            .filter(|line| line.starts_with("call "))
            .map(|line| line.ends_with(" 1"))
            .collect()
    };
    app.client
        .dispatch(backcord_core::application::Action::SelectRoom(
            "lounge".into(),
        ));
    let _ = app.sync();
    assert_eq!(calls(), [true]);
    super::change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Disconnected;
    });
    assert_eq!(calls(), [false]);
    chatwin::set_child(None);
}

/// A chat window kept the passwords and Security's switches it opened with:
/// it went on in the clear once the main window set a chat's password.
#[test]
fn a_password_and_the_security_switches_set_later_reach_the_chat_windows() {
    use crate::{secret_chat::Event as Dialog, settings::Pref};
    use backcord_core::{backcord_discord::secret, security};
    let (mut app, _folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    chatwin::TOLD.with_borrow(|told| {
        assert!(told.iter().any(|line| line.starts_with("guards {")));
    });
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let turn = |app: &mut App, on| {
        let _ = app.update(Message::Settings(crate::settings::Event::Pref(
            Pref::Opsec(on),
        )));
    };
    turn(&mut app, true);
    let _ = chatwin::sync(&app);
    chatwin::TOLD.with_borrow(|told| {
        assert_eq!(told.len(), 1, "once: {told:?}");
        assert!(told[0].starts_with("guards ") && told[0].contains("\"opsec\":true"));
    });
    turn(&mut app, false);
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    let _ = app.update(Message::SecretChat(Dialog::Open(room.clone())));
    let _ = app.update(Message::SecretChat(Dialog::Password("long enough".into())));
    let _ = app.update(Message::SecretChat(Dialog::Save));
    let _ = app.update(Message::SecretChat(Dialog::Open(room.clone())));
    let _ = app.update(Message::SecretChat(Dialog::Remove));
    chatwin::TOLD.with_borrow(|told| {
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].starts_with("secret ") && told[0].contains("long enough"));
        assert!(told[1].contains("\"password\":null"));
    });
    // The chat window's side: it knows it before anything more is sent.
    chatwin::set_child(Some(&room));
    let told = |password: Option<&str>| {
        Message::ChatWin(Event::Secret(chatwin::Secret {
            room: "discord:1:chatwin-secret".into(),
            password: password.map(str::to_owned),
            send: true,
        }))
    };
    let _ = app.update(told(Some("long enough")));
    let known = secret::chat("chatwin-secret");
    assert!(known.is_some_and(|chat| chat.send && chat.password == "long enough"));
    let _ = app.update(told(None));
    assert_eq!(secret::chat("chatwin-secret"), None);
    // It doesn't set one of its own, which the main window wouldn't know.
    let _ = app.update(Message::SecretChat(Dialog::Open(room)));
    assert!(app.secret_chat.is_none() && app.client.state().notice.is_some());
    chatwin::set_child(None);
    assert!(!security::opsec());
}

/// A chat window is the account's the main window was on as it opened: it
/// closes once that one is on another, and isn't opened again for it.
#[test]
fn the_chat_windows_close_as_the_main_window_changes_account() {
    let (mut app, folder) = preview();
    app.layout.prefs.chatwin = Some(true);
    app.client.app.state.discord_user = Some("1".into());
    let _ = chatwin::sync(&app);
    let [(room, _), _] = channels(&app);
    let _ = app.update(Message::ChatWin(Event::Open(room.clone())));
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    // Signing in again to the same account leaves them.
    for user in [None, Some("1".to_owned())] {
        app.client.app.state.discord_user = user;
        let _ = chatwin::sync(&app);
    }
    assert!(chatwin::TOLD.with_borrow(Vec::is_empty));
    assert_eq!(
        chatwin::read_kept(folder.path()).open,
        std::slice::from_ref(&room)
    );
    app.client.app.state.discord_user = Some("2".into());
    let _ = chatwin::sync(&app);
    chatwin::TOLD.with_borrow(|told| assert_eq!(*told, ["close"]));
    assert!(chatwin::read_kept(folder.path()).open.is_empty());
    // Asked for again, it opens anew, as this account's.
    let before = asked().len();
    let _ = app.update(Message::ChatWin(Event::Open(room)));
    assert_eq!(asked().len(), before + 1);
}

/// Log Out in the main window ends its chat windows, told not to keep
/// anything more of the account; a chat window whose login Discord ended
/// closes by itself, once.
#[test]
fn the_chat_windows_end_with_their_login() {
    use backcord_core::{application::DiscordLink, backcord_discord::service::REFUSED_LOGIN, chat};
    for left in [chat::Event::LoggedOut, chat::Event::DiscordUnlinked] {
        let (mut app, folder) = preview();
        app.layout.prefs.chatwin = Some(true);
        let _ = chatwin::sync(&app);
        let [(room, _), _] = channels(&app);
        let _ = app.update(Message::ChatWin(Event::Open(room)));
        assert_eq!(chatwin::read_kept(folder.path()).open.len(), 1);
        chatwin::TOLD.with_borrow_mut(Vec::clear);
        let generation = app.backend_generation;
        app.take_in(generation, vec![left]);
        chatwin::TOLD.with_borrow(|told| assert_eq!(*told, ["ended"]));
        assert!(chatwin::read_kept(folder.path()).open.is_empty());
    }

    let (mut app, _folder) = preview();
    chatwin::set_child(Some("riley"));
    while chatwin::sync(&app).units() > 0 {}
    app.client.app.state.discord_link = Some(DiscordLink::Failed(REFUSED_LOGIN.into()));
    assert_eq!(chatwin::sync(&app).units(), 1, "it closes");
    assert_eq!(chatwin::sync(&app).units(), 0, "once");
    chatwin::set_child(None);
}

#[test]
fn ctrl_shift_click_and_shift_middle_click_open_a_chat_window() {
    let (mut app, _folder) = preview();
    let [(first, _), (second, _)] = channels(&app);
    let front = app.client.state().selected.clone();
    let click = |app: &mut App, room: &str| {
        let _ = app.update(Message::Side(crate::sidebar::Event::Select(
            room.to_owned(),
        )));
    };
    let middle = |app: &mut App, room: &str| {
        let _ = app.update(Message::Bar(crate::window_bar::Event::Tabs(
            crate::tabs::Event::OpenNew(room.to_owned()),
        )));
    };
    // Off, the keys change nothing.
    app.modifiers = Modifiers::SHIFT;
    middle(&mut app, &second);
    assert!(asked().is_empty());
    app.layout.channel_tabs = Default::default();
    app.layout.prefs.chatwin = Some(true);
    let other = if front.as_deref() == Some(first.as_str()) {
        &second
    } else {
        &first
    };
    app.client
        .dispatch(backcord_core::application::Action::OpenChat(other.clone()));
    let _ = app.sync();
    let front = app.client.state().selected.clone();
    let target = if front.as_deref() == Some(first.as_str()) {
        second.clone()
    } else {
        first.clone()
    };
    app.modifiers = Modifiers::CTRL | Modifiers::SHIFT;
    click(&mut app, &target);
    assert_eq!(asked(), std::slice::from_ref(&target));
    assert_eq!(app.client.state().selected, front, "not opened here");
    app.modifiers = Modifiers::SHIFT;
    middle(&mut app, "riley");
    assert_eq!(asked(), [target.clone(), "riley".to_owned()]);
    assert!(app.layout.channel_tabs.open.is_empty(), "no tab");
    // Without them a click opens it here, as ever.
    app.modifiers = Modifiers::empty();
    click(&mut app, &target);
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some(target.as_str())
    );
    assert_eq!(asked().len(), 2);
}

fn write_json(folder: &tempfile::TempDir, name: &str, value: &serde_json::Value) {
    std::fs::write(
        folder.path().join(name),
        serde_json::to_vec(value).expect("JSON"),
    )
    .expect("written");
}

#[test]
fn the_chat_windows_open_at_the_end_open_again_at_the_start_when_asked() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    write_json(
        &folder,
        "layout.json",
        &serde_json::json!({"chatwin": true, "chatwin_restore": true}),
    );
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({"open": ["riley", "games"]}),
    );
    let mut app = start(&folder, true);
    let _ = app.sync();
    assert_eq!(asked(), ["riley"], "one at a time");
    let _ = app.sync();
    assert_eq!(asked().len(), 1);
    let next = |app: &mut App| {
        let _ = app.update(Message::ChatWin(Event::OpenNext));
    };
    next(&mut app);
    assert_eq!(asked(), ["riley", "games"]);
    next(&mut app);
    let _ = app.sync();
    assert_eq!(asked().len(), 2, "once");
    // Those still to open when BACKCORD ends stay in the list.
    let open = chatwin::read_kept(folder.path()).open;
    assert_eq!(open.len(), 2, "{open:?}");

    // One opened by hand meanwhile isn't brought forward again, and none
    // follows once the account goes.
    SPAWNED.with_borrow_mut(Vec::clear);
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({"open": ["riley", "games", "general"]}),
    );
    chatwin::forget_start();
    let mut app = start(&folder, true);
    let _ = app.sync();
    let _ = app.update(Message::ChatWin(Event::Open("games".into())));
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    next(&mut app);
    assert_eq!(asked(), ["riley", "games", "general"]);
    assert!(!chatwin::TOLD.with_borrow(|told| told.iter().any(|line| line == "front")));
    SPAWNED.with_borrow_mut(Vec::clear);
    chatwin::forget_start();
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({"open": ["riley", "games"]}),
    );
    let mut app = start(&folder, true);
    let _ = app.sync();
    chatwin::signed_out(folder.path());
    next(&mut app);
    assert_eq!(asked(), ["riley"]);

    // Not asked, those kept are forgotten.
    SPAWNED.with_borrow_mut(Vec::clear);
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    write_json(
        &folder,
        "layout.json",
        &serde_json::json!({"chatwin": true}),
    );
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({"open": ["riley"], "places": {"riley": {"width": 640, "height": 480}}}),
    );
    // The first start's thread has opened its windows: as a new start.
    chatwin::forget_start();
    let mut app = start(&folder, true);
    let _ = app.sync();
    assert!(asked().is_empty());
    let kept = chatwin::read_kept(folder.path());
    assert!(kept.open.is_empty());
    assert!(kept.places.contains_key("riley"), "its place stays");
}

/// The main window deletes the timed messages sent in a chat window, but a
/// large server on neither's screen here sent it none of them.
#[test]
fn a_chat_windows_server_is_heard_while_its_open() {
    use backcord_core::chat::{Command, DiscordCommand};
    chatwin::forget_start();
    let (mut app, folder) = super::server::discord_server(0, |_, _| {});
    app.layout.prefs.chatwin = Some(true);
    let told = |app: &mut App| -> Vec<Vec<String>> {
        let _ = app.sync();
        std::mem::take(&mut app.client.sent)
            .into_iter()
            .filter_map(|command| match command {
                Command::Discord(DiscordCommand::HearServers { servers }) => Some(servers),
                _ => None,
            })
            .collect()
    };
    assert!(told(&mut app).is_empty(), "no chat window");
    let _ = app.update(Message::ChatWin(Event::Open("discord:10:11".into())));
    assert_eq!(told(&mut app), [["discord:10"]]);
    assert!(told(&mut app).is_empty(), "once");
    // Again as it reconnects.
    super::change(&mut app, |state| state.discord_online = false);
    assert!(told(&mut app).is_empty());
    super::change(&mut app, |state| state.discord_online = true);
    assert_eq!(told(&mut app), [["discord:10"]]);
    // Its windows closed, it's as any other.
    chatwin::signed_out(folder.path());
    assert_eq!(told(&mut app), [Vec::<String>::new()]);
    assert!(told(&mut app).is_empty());
    // One closed by its own button left its server among them for good.
    let _ = app.update(Message::ChatWin(Event::Open("discord:10:11".into())));
    assert_eq!(told(&mut app), [["discord:10"]]);
    chatwin::end_by_hand("discord:10:11");
    assert_eq!(told(&mut app), [Vec::<String>::new()]);
    assert!(told(&mut app).is_empty());
}

#[test]
fn a_chat_window_shows_its_conversation_alone_and_keeps_its_own_place() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    write_json(
        &folder,
        "layout.json",
        &serde_json::json!({"chatwin": true, "auto_bump": true, "keybinds": []}),
    );
    // The preview's channels, from a main window's start.
    let (room, name, other_name) = {
        let app = start(&folder, true);
        let [(room, name), (_, other_name)] = channels(&app);
        (room, name, other_name)
    };
    write_json(
        &folder,
        "chatwin.json",
        &serde_json::json!({
            "open": [room, "riley"],
            "places": {room.clone(): {"width": 700, "height": 500, "position": [30, 40], "on_top": true}},
        }),
    );
    crate::layout::flush(folder.path());
    // What acts by itself among the newer plug-ins is on in the file too.
    write_json(
        &folder,
        "layout.json",
        &serde_json::json!({
            "chatwin": true,
            "auto_bump": true,
            "auto_purge_on": {"media_only": true},
            "badge_farmer": true,
            "name_history": true,
            "people_plus": {"streaks": true, "friend_tags": true},
            "keybinds": [],
            "mp5_on": {"gift_redeem": true, "mention_shield": true},
            "mp2_on": {"autosave_files": true, "greentext": true},
            "mq9_on": {"channel_bridge": true, "giveaway_joiner": true, "soften": true},
            "mq4_on": {"aurora": true, "dm_by_id": true},
            "mr5_on": {"bot_manager": true, "dev_portal": true},
            "mr4_on": {"irc_bridge": true, "folder_mirror": true, "script_cli": true},
        }),
    );
    let before = std::fs::read(folder.path().join("layout.json")).expect("the layout");
    let started = chatwin::PLUGINS_STARTED.get();
    assert!(started > 0, "the main window's custom plug-ins");
    chatwin::set_child(Some(&room));
    let mut app = start(&folder, true);
    assert_eq!(chatwin::PLUGINS_STARTED.get(), started, "not run here too");
    assert!(chatwin::is_child());
    assert!(!chatwin::on(&app.layout.prefs), "it opens no windows");
    assert_eq!(app.layout.prefs.auto_bump, Some(false), "nor bumps");
    let prefs = &app.layout.prefs;
    assert!(prefs.auto_purge_on.is_empty(), "nor purges");
    assert_eq!(prefs.badge_farmer, Some(false), "nor farms badges");
    assert_eq!(prefs.name_history, Some(false), "nor keeps names");
    assert_ne!(prefs.people_plus.get("streaks"), Some(&true), "nor counts");
    assert_eq!(prefs.people_plus.get("friend_tags"), Some(&true));
    assert_ne!(prefs.mp5_on.get("gift_redeem"), Some(&true), "nor redeems");
    assert_ne!(prefs.mp2_on.get("autosave_files"), Some(&true), "nor saves");
    assert_eq!(
        prefs.mp5_on.get("mention_shield"),
        Some(&true),
        "what shows stays"
    );
    assert_eq!(prefs.mp2_on.get("greentext"), Some(&true));
    assert_ne!(
        prefs.mq9_on.get("channel_bridge"),
        Some(&true),
        "nor bridges"
    );
    assert_ne!(
        prefs.mq9_on.get("giveaway_joiner"),
        Some(&true),
        "nor joins"
    );
    assert_ne!(prefs.mq4_on.get("aurora"), Some(&true), "nor lights");
    assert_eq!(prefs.mq9_on.get("soften"), Some(&true));
    assert_eq!(prefs.mq4_on.get("dm_by_id"), Some(&true));
    assert_ne!(
        prefs.mr5_on.get("bot_manager"),
        Some(&true),
        "nor runs bots"
    );
    assert_eq!(prefs.mr5_on.get("dev_portal"), Some(&true));
    assert_ne!(prefs.mr4_on.get("irc_bridge"), Some(&true), "nor IRC");
    assert_ne!(
        prefs.mr4_on.get("folder_mirror"),
        Some(&true),
        "nor mirrors"
    );
    let _ = chatwin::start_child(&mut app);
    assert_eq!(app.shell.size, Some(Size::new(700.0, 500.0)));
    assert_eq!(app.shell.position, Some([30, 40]));
    assert!(!app.shell.own_title_bar);
    let mut settings = iced::window::Settings::default();
    chatwin::window_settings(&mut settings);
    assert_eq!(settings.level, iced::window::Level::AlwaysOnTop);
    assert!(settings.min_size.is_some_and(|least| least.width < 600.0));
    // Its conversation opens, alone: no sidebar beside it.
    let _ = app.update(Message::ChatWin(Event::Show));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert_eq!(crate::conversation::navigation(&app.layout), 0.0);
    assert!(!shows(&app, &other_name), "no channel list");
    let title = app.title(app.shell.window.expect("its window"));
    assert!(
        title.contains(&name) && title.ends_with(" - BACKCORD"),
        "{title}"
    );
    // Its pin is Remove From Top while it stays on top.
    assert!(
        chatwin::header_button(&app.layout.prefs, Some(&room))
            .is_some_and(|(_, label, ..)| label == "Remove From Top")
    );
    // It tells of nothing itself.
    assert!(chatwin::hushes(&alert("riley", false)));
    assert!(chatwin::hushes(&alert("riley", true)));
    // It opened at 700 by 500, less than the main window's layout takes:
    // zoomed out to fit that, it came smaller each time.
    app.shell.frame = Size::new(700.0, 500.0);
    app.shell.zoom_fitted = false;
    app.fit_zoom();
    assert_eq!((app.shell.zoom, app.shell.frame.width), (1.0, 700.0));
    // Moved and resized, its place is kept for its conversation, and Stay
    // on Top with it; layout.json is left as the main window wrote it.
    app.shell.frame = Size::new(820.0, 640.0);
    app.shell.position = Some([-5, 12]);
    app.keep_placement();
    let _ = app.update(Message::ChatWin(Event::OnTop(false)));
    let factor = app.window_factor();
    assert_eq!(
        chatwin::read_kept(folder.path()).places.get(&room),
        Some(&Place {
            width: (820.0 * factor).round() as u32,
            height: (640.0 * factor).round() as u32,
            position: Some([-5, 12]),
            on_top: false,
        })
    );
    // Maximized, its place isn't kept, but Stay on Top still is.
    app.shell.maximized = true;
    let _ = app.update(Message::ChatWin(Event::OnTop(true)));
    assert!(
        chatwin::read_kept(folder.path())
            .places
            .get(&room)
            .is_some_and(|place| place.on_top && place.width == (820.0 * factor).round() as u32),
        "Stay on Top kept while maximized"
    );
    app.shell.maximized = false;
    let _ = app.update(Message::ChatWin(Event::OnTop(false)));
    assert_eq!(app.layout.placement, None);
    crate::layout::store(folder.path(), "members_hidden", true);
    crate::layout::flush(folder.path());
    assert_eq!(
        std::fs::read(folder.path().join("layout.json")).expect("the layout"),
        before
    );
    // The culprit finder's search is the main window's: a chat window
    // neither takes it up nor touches its file.
    let search = backcord_core::sysplus_safe::Culprit::begin(vec!["a".into(), "b".into()])
        .expect("a search");
    search.write(folder.path());
    let _ = crate::sysplus_safe::boot(&mut app);
    assert!(app.sysplus.culprit.is_none());
    assert_eq!(
        backcord_core::sysplus_safe::Culprit::read(folder.path()),
        Some(search)
    );
    backcord_core::sysplus_safe::Culprit::forget(folder.path());
    // Closed by its own button, it's no longer one of the windows open.
    chatwin::closing(&app);
    let kept: Kept = chatwin::read_kept(folder.path());
    assert_eq!(kept.open, ["riley"]);
    chatwin::set_child(None);
}

/// The main window with #general in a chat window, which is in Lounge's
/// call: what that window said waits for `chatwin::hear_asked`.
fn general_window_in_lounge() -> (App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::permission;
    chatwin::forget_start();
    SPAWNED.with_borrow_mut(Vec::clear);
    chatwin::SPAWNED_ON_CPU.with_borrow_mut(Vec::clear);
    let (mut app, folder) =
        super::server::discord_server(permission::CONNECT | permission::SPEAK, |_, _| {});
    app.layout.prefs.chatwin = Some(true);
    let _ = app.update(Message::ChatWin(Event::Open(GENERAL.into())));
    chatwin::set_child(Some(GENERAL));
    super::change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Connected;
        state.voice.room = Some(LOUNGE.into());
    });
    (app, folder)
}

const GENERAL: &str = "discord:10:11";
const LOUNGE: &str = "discord:10:14";

/// The main window again, in no call itself.
fn main_again(app: &mut App) {
    chatwin::set_child(None);
    super::change(app, |state| {
        state.voice = backcord_core::voice::State::default();
    });
}

/// The calls the windows were told to join again.
fn told_to_rejoin() -> Vec<Event> {
    chatwin::TOLD
        .take()
        .iter()
        .filter(|line| line.starts_with("rejoin "))
        .map(|line| chatwin::heard(line).expect("it can be read"))
        .collect()
}

fn joins(app: &mut App) -> usize {
    use backcord_core::{chat::Command, voice};
    std::mem::take(&mut app.client.sent)
        .iter()
        .filter(|sent| matches!(sent, Command::Voice(voice::Command::Join(_))))
        .count()
}

/// Started again by itself, a chat window without a graphics card was no
/// longer the main window's, and ended with its call.
#[test]
fn a_chat_window_that_lost_the_card_opens_again_on_the_cpu_in_its_call() {
    let (mut app, _folder) = general_window_in_lounge();
    assert!(crate::sync::hand_on_lost_call(), "the main window is told");
    main_again(&mut app);
    assert!(
        !crate::sync::hand_on_lost_call(),
        "its own is no chat window"
    );
    let _ = app.sync();
    SPAWNED.with_borrow_mut(Vec::clear);
    app.client.sent.clear();
    let _ = told_to_rejoin();

    chatwin::hear_asked();
    let _ = app.sync();
    assert_eq!(asked(), [GENERAL]);
    chatwin::SPAWNED_ON_CPU.with_borrow(|on_cpu| assert_eq!(*on_cpu, [GENERAL]));
    let mut told = told_to_rejoin();
    assert_eq!(told.len(), 1);
    assert_eq!(joins(&mut app), 0, "not in the main window");
    let _ = app.sync();
    assert_eq!(asked().len(), 1, "once");

    // The window's side.
    chatwin::set_child(Some(GENERAL));
    let _ = app.update(Message::ChatWin(told.remove(0)));
    assert_eq!(joins(&mut app), 1);
    chatwin::set_child(None);
}

/// The main window losing the graphics card ends its chat windows: the one in
/// a call opens again, though the others aren't asked to, and joins it.
#[test]
fn a_chat_windows_call_comes_back_after_the_main_window_restarts_on_the_cpu() {
    let (mut app, folder) = general_window_in_lounge();
    main_again(&mut app);
    chatwin::hear_asked();
    chatwin::set_calling(GENERAL, true);
    crate::sync::keep_lost_call(folder.path());
    crate::layout::flush(folder.path());
    let lost = crate::layout::Layout::read(folder.path()).lost_call;
    let kept = lost.clone().expect("the call is kept");
    assert_eq!((&*kept.user, &*kept.room), ("1", LOUNGE));
    assert_eq!(kept.window.as_deref(), Some(GENERAL));

    chatwin::forget_start();
    SPAWNED.with_borrow_mut(Vec::clear);
    let _ = told_to_rejoin();
    let (mut app, _folder) = {
        use backcord_core::backcord_discord::ready::permission;
        super::server::discord_server(permission::CONNECT | permission::SPEAK, |_, _| {})
    };
    app.layout.lost_call = lost;
    app.client.sent.clear();
    let _ = app.sync();
    assert_eq!(asked(), [GENERAL]);
    let _ = app.sync();
    assert_eq!(asked().len(), 1, "once");
    assert_eq!(told_to_rejoin().len(), 1);
    assert_eq!(joins(&mut app), 0, "the main window leaves it the call");
}

/// A call in a chat window the computer slept through goes on muted whichever
/// window sees the sleep first, for a restart of either too.
#[test]
fn a_chat_windows_call_slept_through_comes_back_muted() {
    let unmuted = crate::layout::Hushed {
        muted: false,
        deafened: false,
    };
    // The chat window sees it, and tells the main one.
    let (mut app, _folder) = general_window_in_lounge();
    app.layout.hushed.insert("1".into(), unmuted);
    crate::call::pretend_slept();
    let _ = app.sync();
    assert!(!crate::account::joins(&app).0);
    main_again(&mut app);
    app.layout.hushed.insert("1".into(), unmuted);
    chatwin::hear_asked();
    let _ = app.sync();
    assert!(!crate::account::joins(&app).0, "told");

    // The main one does, with the window's call going on.
    let (mut app, folder) = general_window_in_lounge();
    main_again(&mut app);
    chatwin::hear_asked();
    app.layout.hushed.insert("1".into(), unmuted);
    let _ = app.update(Message::Nothing);
    chatwin::set_calling(GENERAL, true);
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    crate::call::pretend_slept();
    let _ = app.sync();
    let _ = app.update(Message::Nothing);
    let _ = app.update(Message::Nothing);
    let told = chatwin::TOLD.take();
    let muted = r#"hushed ["1",{"muted":true,"deafened":false}]"#;
    assert!(told.iter().any(|line| line == muted), "{told:?}");
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert!(!kept.joins(Some("1")).0, "for the next start");
}
