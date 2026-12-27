//! Workspaces, Server Hours and the notes of servers (`place_tools.rs`,
//! `floating_notes.rs`): what the rail lists, the menus' rows and what's kept.

use iced::Point;

use super::{change, preview};
use crate::{
    app::{App, Message},
    menus::MenuAct,
    place_tools::{Event, Hours},
    settings::{
        Extra,
        place_tools_page::{PlaceTools, is_on},
    },
};

/// The servers the rail lists, in folders or not.
fn listed(app: &App) -> Vec<String> {
    let servers = &app.client.state().servers;
    app.rail
        .items
        .iter()
        .filter(|item| servers.iter().any(|server| server.id == item.id))
        .map(|item| item.id.clone())
        .collect()
}

fn turn_on(app: &mut App, plugin: PlaceTools) {
    app.layout.prefs.ms1_on.insert(plugin.key().into(), true);
    let _ = app.sync();
}

fn keep(app: &mut App, key: &str, text: &str) {
    app.layout.prefs.ms1_text.insert(key.into(), text.into());
    let _ = app.sync();
}

/// The preview with three servers out of any folder, the DMs open.
fn three() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        let one = state.servers[0].clone();
        state.servers = ["one", "two", "three"]
            .map(|id| {
                let mut server = (*one).clone();
                server.id = id.into();
                server.name = id.into();
                server.folder = None;
                server.channels.clear();
                std::sync::Arc::new(server)
            })
            .to_vec();
        state.navigation = backcord_core::application::Navigation::DirectMessages;
        state.discord_online = true;
    });
    (app, folder)
}

#[test]
fn a_workspace_shows_its_servers_alone_and_all_again() {
    let (mut app, _folder) = three();
    assert!(!is_on(&app.layout.prefs, PlaceTools::Workspaces));
    assert!(app.rail.spaces.is_empty(), "off unless turned on");
    turn_on(&mut app, PlaceTools::Workspaces);
    assert_eq!(app.rail.spaces.len(), 3);
    keep(&mut app, "workspace_servers:2", "two");
    assert_eq!(listed(&app), ["one", "two", "three"], "none is shown yet");

    let _ = app.update(Message::PlaceTools(Event::Light("2")));
    assert_eq!(listed(&app), ["two"]);
    assert!(app.rail.spaces[1].lit);
    // The core still has them all, in Discord's order.
    assert_eq!(app.client.state().servers.len(), 3);

    // The open one shows too.
    change(&mut app, |state| {
        state.navigation = backcord_core::application::Navigation::Server("three".into());
    });
    assert_eq!(listed(&app), ["two", "three"]);
    let _ = app.update(Message::PlaceTools(Event::Light("2")));
    assert_eq!(listed(&app), ["one", "two", "three"]);
}

#[test]
fn an_empty_workspace_opens_its_settings() {
    let (mut app, _folder) = three();
    turn_on(&mut app, PlaceTools::Workspaces);
    let _ = app.update(Message::PlaceTools(Event::Light("1")));
    assert_eq!(listed(&app).len(), 3, "never an empty rail");
    let settings = app.win.settings.get().expect("Settings");
    assert_eq!(
        settings.extra_open(),
        Some(Extra::PlaceTools(PlaceTools::Workspaces))
    );
}

#[test]
fn a_server_joined_goes_into_the_workspace_shown() {
    let (mut app, _folder) = three();
    turn_on(&mut app, PlaceTools::Workspaces);
    keep(&mut app, "workspace_servers:2", "two");
    let _ = app.update(Message::PlaceTools(Event::Light("2")));
    change(&mut app, |state| {
        let mut server = (*state.servers[0]).clone();
        server.id = "four".into();
        state.servers.push(std::sync::Arc::new(server));
    });
    assert_eq!(listed(&app), ["two", "four"]);
    assert_eq!(app.layout.prefs.ms1_text["workspace_servers:2"], "two four");
}

#[test]
fn a_server_hides_in_its_hours_and_one_wake_waits_for_their_end() {
    let (mut app, _folder) = three();
    // From an hour ago until in two, so that no minute passing matters.
    let now = backcord_core::clock::local_minute();
    let time = |minute: u16| format!("{:02}:{:02}", minute % 1440 / 60, minute % 60);
    let (from, to) = (time(now + 1380), time(now + 120));
    let hours = Hours {
        from: &from,
        to: &to,
        days: "1234567",
    };
    keep(&mut app, "hours:two", &hours.kept());
    assert_eq!(listed(&app).len(), 3, "off, it hides none");
    assert!(crate::place_tools::subscription(&app).is_none());
    turn_on(&mut app, PlaceTools::ServerHours);
    assert_eq!(listed(&app), ["one", "three"]);
    assert!(crate::place_tools::subscription(&app).is_some());
    // No day ticked: none.
    keep(&mut app, "hours:two", &Hours { days: "", ..hours }.kept());
    assert_eq!(listed(&app).len(), 3);
}

/// The hours to choose open with the menu closed, chosen already or not.
#[test]
fn hide_at_certain_hours_closes_the_menu() {
    let (mut app, _folder) = three();
    turn_on(&mut app, PlaceTools::ServerHours);
    for _ in 0..2 {
        let _ = crate::place_menus::open_place_menu(&mut app, "two", Point::new(10.0, 10.0), false);
        crate::menu_folds::unfold_all(&mut app);
        let rows = &app.win.menu.as_ref().expect("a menu").rows;
        let at = rows.iter().position(|row| row.key == "hours|two");
        let _ = crate::menus::choose(&mut app, at.expect("its row"));
        assert!(app.win.menu.is_none());
        assert!(app.layout.prefs.ms1_text.contains_key("hours:two"));
    }
}

#[test]
fn a_servers_menu_has_its_note_workspaces_and_hours() {
    let (mut app, _folder) = three();
    let rows = |app: &mut App| -> Vec<(String, String)> {
        let _ = crate::place_menus::open_place_menu(app, "two", Point::new(10.0, 10.0), false);
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.take().expect("a menu");
        let mine = |row: &&crate::menus::MenuRow| matches!(row.act, MenuAct::PlaceTools);
        menu.rows
            .iter()
            .filter(mine)
            .map(|row| (row.label.to_string(), row.key.clone()))
            .collect()
    };
    assert!(rows(&mut app).is_empty(), "all off");
    app.layout.prefs.floating_notes = Some(true);
    turn_on(&mut app, PlaceTools::Workspaces);
    turn_on(&mut app, PlaceTools::ServerHours);
    let row = |label: &str, key: &str| (label.to_owned(), key.to_owned());
    assert_eq!(
        rows(&mut app),
        [
            row("Notes", "note|two"),
            row("Workspaces", ""),
            row("Hide at Certain Hours", "hours|two"),
        ]
    );
    let act = |app: &mut App, key: &str| {
        let _ = crate::place_tools::menu_act(app, key, iced::Task::none());
    };
    // A chat window writes no settings, notes neither.
    crate::chatwin::set_child(Some("discord:1:5"));
    let row_keys: Vec<String> = crate::place_tools::rows(&app.layout.prefs, "two", true)
        .into_iter()
        .map(|row| row.key)
        .collect();
    crate::chatwin::set_child(None);
    assert!(!row_keys.contains(&"note|two".to_owned()), "{row_keys:?}");
    act(&mut app, "3|two");
    assert_eq!(app.layout.prefs.ms1_text["workspace_servers:3"], "two");
    act(&mut app, "3|two");
    assert!(
        !app.layout
            .prefs
            .ms1_text
            .contains_key("workspace_servers:3")
    );
    act(&mut app, "hours|two");
    assert_eq!(app.layout.prefs.ms1_text["hours:two"], Hours::NIGHT.kept());
}

/// Sealed, what's kept isn't written over: it opens once the key comes.
#[test]
fn what_doesnt_open_is_never_written_over() {
    use backcord_core::backcord_discord::kept_secrets::seal_all;
    let (mut app, folder) = three();
    let key = [3; 32];
    // Sealed by its own name, wherever it was.
    let mut sealed = serde_json::json!({ "mt1_text": { "hours:two": "NIGHT", "two": "NOTE" } });
    seal_all(&key, &mut sealed);
    let sealed = |name: &str| {
        sealed["mt1_text"][name]
            .as_str()
            .expect("sealed")
            .to_owned()
    };
    let prefs = &mut app.layout.prefs;
    prefs.floating_notes = Some(true);
    prefs
        .ms1_text
        .insert("hours:two".into(), sealed("hours:two"));
    prefs.notes_by_room.insert("two".into(), sealed("two"));
    crate::place_tools::keep(&mut app, "hours:two".into(), "other".into());
    let note = |app: &mut App| {
        let open = crate::floating_notes::Event::Open("two".into());
        let _ = app.update(Message::Notes(open));
    };
    note(&mut app);
    assert!(!app.notes.open);
    assert_eq!(app.layout.prefs.ms1_text["hours:two"], sealed("hours:two"));
    assert_eq!(app.layout.prefs.notes_by_room["two"], sealed("two"));

    crate::layout::store_says(folder.path(), Some(key));
    let came = crate::shell::Event::Heard(crate::desktop::Heard::KeyCame);
    let _ = app.update(Message::Shell(came));
    assert_eq!(app.layout.prefs.ms1_text["hours:two"], "NIGHT");
    assert_eq!(app.layout.prefs.notes_by_room["two"], "NOTE");
    crate::place_tools::keep(&mut app, "hours:two".into(), "other".into());
    assert_eq!(app.layout.prefs.ms1_text["hours:two"], "other");
    note(&mut app);
    assert!(app.notes.open);
}

#[test]
fn a_server_has_notes_of_its_own() {
    use iced::widget::text_editor::{Action, Edit};
    let (mut app, _folder) = three();
    app.layout.prefs.floating_notes = Some(true);
    let _ = crate::place_tools::menu_act(&mut app, "note|two", iced::Task::none());
    assert!(app.notes.open);
    for letter in "Mods: Sam".chars() {
        let edit = Action::Edit(Edit::Insert(letter));
        let _ = app.update(Message::Notes(crate::floating_notes::Event::Edit(edit)));
    }
    assert_eq!(app.layout.prefs.notes_by_room["two"], "Mods: Sam");
    let line = |app: &App, id: &str| crate::floating_notes::first_line(&app.layout.prefs, id);
    assert_eq!(line(&app, "two").as_deref(), Some("Mods: Sam"));
    assert_eq!(line(&app, "one"), None);
    let notes = &mut app.layout.prefs.notes_by_room;
    notes.insert("one".into(), format!("\n {} \nmore", "a".repeat(130)));
    notes.insert("three".into(), "bck-sealed-1:AAAA".into());
    assert_eq!(line(&app, "one"), Some("a".repeat(120) + "…"));
    assert_eq!(line(&app, "three"), None, "another computer's");
    app.layout.prefs.floating_notes = Some(false);
    assert_eq!(line(&app, "two"), None);
}
