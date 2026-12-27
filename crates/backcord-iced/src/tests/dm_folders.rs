//! The DM home's folders and picks: DMs picked with Ctrl, their menu, a
//! folder named in place, and DMs dragged into it and out.

use super::*;
use crate::arrange::{DmTarget, Event as Drag};
use crate::sidebar::{Event, SideRow};
use backcord_core::application::Navigation;

/// The preview's DM home, as an account's: pins and folders take.
fn dm_home() -> (App, tempfile::TempDir, Vec<String>) {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        state.preview = false;
        state.navigation = Navigation::DirectMessages;
    });
    let dms: Vec<String> = app
        .client
        .state()
        .rooms
        .iter()
        .filter(|room| room.direct && !room.request)
        .map(|room| room.id.clone())
        .collect();
    assert!(dms.len() >= 3, "{dms:?}");
    (app, folder, dms)
}

fn labels(app: &App) -> Vec<String> {
    app.win
        .menu
        .as_ref()
        .map(|menu| menu.rows.iter().map(|row| row.label.to_string()).collect())
        .unwrap_or_default()
}

fn choose(app: &mut App, label: &str) {
    let at = labels(app)
        .iter()
        .position(|shown| shown == label)
        .unwrap_or_else(|| panic!("{label} in {:?}", labels(app)));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
}

/// The rows' keys, from the first DM folder or DM on.
fn listed(app: &App) -> Vec<String> {
    app.sidebar
        .rows
        .iter()
        .filter(|row| matches!(row, SideRow::Room(_) | SideRow::DmFolder { .. }))
        .map(SideRow::key)
        .collect()
}

fn drop_on(app: &mut App, room: &str, onto: DmTarget) {
    let _ = app.update(Message::Arrange(Drag::TakeDm(room.into())));
    let over = Point::new(crate::rail::WIDTH + 100.0, app.shell.frame.height / 2.0);
    let _ = app.update(Message::Arrange(Drag::At(over)));
    let _ = app.update(Message::Arrange(Drag::OntoDm(onto, true)));
    let _ = app.update(Message::Arrange(Drag::Drop));
}

#[test]
fn dms_picked_with_ctrl_go_in_a_folder_named_in_place() {
    let (mut app, _folder, dms) = dm_home();
    let selected = app.client.state().selected.clone();
    app.modifiers = iced::keyboard::Modifiers::CTRL;
    for dm in &dms[..2] {
        let _ = app.update(Message::Side(Event::Select(dm.clone())));
    }
    app.modifiers = iced::keyboard::Modifiers::default();
    assert_eq!(app.sidebar.dm_picked, dms[..2]);
    assert_eq!(app.client.state().selected, selected, "picked, not opened");
    // A right click on one of them: their menu.
    let _ = app.update(Message::Side(Event::Menu(
        dms[1].clone(),
        Point::new(200.0, 200.0),
    )));
    let shown = labels(&app);
    assert_eq!(shown[0], "2 conversations picked");
    assert!(shown.contains(&"Pin".to_owned()), "{shown:?}");
    choose(&mut app, "New folder");
    let state = app.client.state();
    assert_eq!(state.dm_folders.len(), 1);
    let folder = state.dm_folders[0].clone();
    assert_eq!(folder.rooms, dms[..2]);
    assert!(app.sidebar.dm_picked.is_empty(), "the picking ends");
    // Its heading, then its DMs, set in, before the rest.
    let rows = listed(&app);
    assert_eq!(
        rows[..3],
        [folder.id.clone(), dms[0].clone(), dms[1].clone()]
    );
    // Named in place, and kept in layout.json.
    assert_eq!(
        app.sidebar.renaming,
        Some((folder.id.clone(), String::new()))
    );
    let _ = app.update(Message::Side(Event::FolderName("Amici".into())));
    let _ = app.update(Message::Side(Event::FolderRenamed));
    assert_eq!(app.client.state().dm_folders[0].name, "Amici");
    assert_eq!(app.layout.dm_folders, app.client.state().dm_folders);
    // A click folds it to its heading.
    let _ = app.update(Message::Side(Event::ToggleFolder(folder.id.clone())));
    assert!(
        !listed(&app).contains(&dms[0]) || app.client.state().selected.as_ref() == Some(&dms[0])
    );
    // A search finds them in it all the same.
    let name = {
        let rooms = &app.client.state().rooms;
        let room = rooms.iter().find(|room| room.id == dms[0]);
        room.expect("the DM").name.clone()
    };
    let _ = app.update(Message::Side(Event::Filter(name)));
    assert!(listed(&app).contains(&dms[0]), "found in a folded folder");
    let _ = app.update(Message::Side(Event::Filter(String::new())));
    let _ = app.update(Message::Side(Event::ToggleFolder(folder.id.clone())));

    // Another DM dragged onto the folder goes in it; dragged onto the
    // heading, out again.
    drop_on(&mut app, &dms[2], DmTarget::Folder(folder.id));
    assert_eq!(app.client.state().dm_folders[0].rooms, dms[..3]);
    drop_on(&mut app, &dms[2], DmTarget::Loose);
    assert_eq!(app.client.state().dm_folders[0].rooms, dms[..2]);
    // Onto a DM out of any folder, a new folder of both.
    drop_on(&mut app, &dms[0], DmTarget::Room(dms[2].clone()));
    let folders = &app.client.state().dm_folders;
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[1].rooms, [dms[2].clone(), dms[0].clone()]);
    assert_eq!(app.layout.dm_folders, *folders);
}

/// A name being typed is kept by going to a DM or to another place, as by
/// Enter; Escape leaves the one there was, and marks nothing read.
#[test]
fn a_folders_name_is_kept_by_going_elsewhere_and_let_go_by_escape() {
    let (mut app, _folder, dms) = dm_home();
    drop_on(&mut app, &dms[0], DmTarget::Room(dms[1].clone()));
    let id = app.client.state().dm_folders[0].id.clone();
    let name = |app: &App| app.client.state().dm_folders[0].name.clone();
    let _ = app.update(Message::Side(Event::FolderName("Amici".into())));
    let _ = app.update(Message::Side(Event::Select(dms[2].clone())));
    assert_eq!(app.sidebar.renaming, None);
    assert_eq!(name(&app), "Amici");
    assert_eq!(app.layout.dm_folders, app.client.state().dm_folders);

    app.sidebar.renaming = Some((id.clone(), "Scuola".into()));
    let _ = app.update(Message::Rail(crate::rail::Event::Favorites));
    assert_eq!(app.sidebar.renaming, None);
    assert_eq!(name(&app), "Scuola");
    let _ = app.update(Message::Rail(crate::rail::Event::Home));

    // Gone by the keys, a link or a notification, not a click on a list.
    app.sidebar.renaming = Some((id.clone(), "Lavoro".into()));
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::Favorites,
        ));
    let _ = app.sync();
    assert_eq!(app.sidebar.renaming, None);
    assert_eq!(name(&app), "Lavoro");
    app.sidebar.renaming = Some((id.clone(), "Scuola".into()));
    let _ = app.update(Message::Rail(crate::rail::Event::Home));

    // The field's own Escape, then one no field took.
    app.sidebar.renaming = Some((id.clone(), "x".into()));
    let _ = app.update(Message::Side(Event::FolderNameLeft));
    assert_eq!(app.sidebar.renaming, None);
    app.sidebar.renaming = Some((id, "x".into()));
    let _ = app.escape();
    assert_eq!(app.sidebar.renaming, None);
    assert_eq!(name(&app), "Scuola");
}

/// A DM dropped onto another out of any folder makes a folder named in
/// place, even when it empties the folder it came from.
#[test]
fn a_folder_made_by_emptying_another_is_named_in_place() {
    let (mut app, _folder, dms) = dm_home();
    let _ = app.update(Message::Side(Event::Menu(
        dms[0].clone(),
        Point::new(200.0, 200.0),
    )));
    choose(&mut app, "New folder");
    let first = app.client.state().dm_folders[0].id.clone();
    app.sidebar.renaming = None;
    drop_on(&mut app, &dms[0], DmTarget::Room(dms[1].clone()));
    let folders = &app.client.state().dm_folders;
    let made = folders
        .iter()
        .find(|folder| folder.id != first)
        .expect("a new folder");
    assert_eq!(app.sidebar.renaming, Some((made.id.clone(), String::new())));
}

#[test]
fn a_dms_menu_pins_it_over_the_folders_and_starts_one() {
    let (mut app, _folder, dms) = dm_home();
    let menu = |app: &mut App, room: &str| {
        let _ = app.update(Message::Side(Event::Menu(
            room.into(),
            Point::new(200.0, 200.0),
        )));
    };
    menu(&mut app, &dms[0]);
    let shown = labels(&app);
    let pin = shown.iter().position(|label| label == "Pin").expect("Pin");
    assert_eq!(shown[pin + 1], "New folder");
    choose(&mut app, "New folder");
    let folder = app.client.state().dm_folders[0].id.clone();
    // Pinned, a DM goes over the folders.
    menu(&mut app, &dms[1]);
    choose(&mut app, "Pin");
    assert_eq!(
        listed(&app)[..3],
        [dms[1].clone(), folder.clone(), dms[0].clone()]
    );
    assert_eq!(app.layout.pinned, [dms[1].clone()]);
    // The folder's own menu renames it or deletes it.
    menu(&mut app, &folder);
    assert_eq!(labels(&app), ["Rename folder", "Delete folder"]);
    choose(&mut app, "Delete folder");
    assert!(app.client.state().dm_folders.is_empty());
    assert!(app.layout.dm_folders.is_empty());
}

/// A DM carried says what its row's middle is over; let go on another, both
/// go in a new folder that pops in, and one folded takes its own back.
#[test]
fn a_dm_carried_onto_another_makes_a_folder_that_moves_as_the_rails() {
    use crate::{app::key, sidebar::target_at, widgets::motion::set_phoenix};
    let (mut app, _folder, dms) = dm_home();
    let _ = app.sync();
    set_phoenix(true);
    let middle = |app: &App, id: &str| {
        let mut top = 0.0;
        for row in &app.sidebar.rows {
            if row.key() == id {
                return top + row.height() / 2.0;
            }
            top += row.height();
        }
        panic!("{id} is listed");
    };
    let held = [dms[0].clone()];
    let over = |app: &App, id: &str| target_at(&app.sidebar.rows, &held, middle(app, id));
    assert_eq!(over(&app, &dms[1]), Some(DmTarget::Room(dms[1].clone())));
    assert_eq!(over(&app, &dms[0]), None, "its own place");
    let _ = app.update(Message::Arrange(Drag::TakeDm(dms[0].clone())));
    let onto = DmTarget::Room(dms[1].clone());
    let _ = app.update(Message::Arrange(Drag::OntoDm(onto.clone(), true)));
    assert!(app.sidebar.dm_aimed(&onto));
    // The preview has the workspace to draw.
    change(&mut app, |state| state.preview = true);
    assert!(shows(&app, "Friday crew"), "drawn while it's carried");
    change(&mut app, |state| state.preview = false);
    let _ = app.update(Message::Arrange(Drag::Drop));
    let made = app.client.state().dm_folders[0].id.clone();
    let (came, went) = app.sidebar.dms.changed();
    assert_eq!((came, went.len()), (vec![key(&made)], 0));
    // Escape leaves everything as it was.
    let _ = app.update(Message::Arrange(Drag::TakeDm(dms[2].clone())));
    let _ = app.update(Message::Arrange(Drag::OntoDm(onto, true)));
    let _ = app.update(Message::Arrange(Drag::Cancel));
    assert!(app.sidebar.dm_moving.is_none());
    assert_eq!(app.client.state().dm_folders[0].rooms.len(), 2);
    let _ = app.update(Message::Side(Event::ToggleFolder(made)));
    let (_, went) = app.sidebar.dms.changed();
    set_phoenix(false);
    assert!(!went.is_empty(), "they go into it");
}

/// Several DMs picked and dragged go together, whether the drop or the
/// click elsewhere that ends the picking comes first.
#[test]
fn dms_picked_go_together_whichever_message_comes_first() {
    use crate::rail::Event::Elsewhere;
    for elsewhere_first in [true, false] {
        let (mut app, _folder, dms) = dm_home();
        let _ = app.sync();
        app.sidebar.dm_picked = vec![dms[0].clone(), dms[2].clone()];
        let _ = app.update(Message::Arrange(Drag::TakeDm(dms[0].clone())));
        let onto = DmTarget::Room(dms[1].clone());
        let _ = app.update(Message::Arrange(Drag::OntoDm(onto, true)));
        if elsewhere_first {
            let _ = app.update(Message::Rail(Elsewhere));
            assert_eq!(app.sidebar.dm_picked.len(), 2, "a drag is on");
        }
        let _ = app.update(Message::Arrange(Drag::Drop));
        let _ = app.update(Message::Rail(Elsewhere));
        let mut together = app.client.state().dm_folders[0].rooms.clone();
        let mut wanted = dms[..3].to_vec();
        together.sort();
        wanted.sort();
        assert_eq!(together, wanted, "{elsewhere_first}");
    }
}
