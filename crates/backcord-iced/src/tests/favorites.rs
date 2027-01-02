//! The Favorites: added from a conversation's menu, a star on the rail
//! that opens them as a list of their own, and categories of them made,
//! renamed in place, filled by dragging and deleted.

use super::*;
use crate::arrange::{DmTarget, Event as Drag};
use crate::favorite_dialog::{Event as Dialog, Shown};
use crate::sidebar::{Event, SideRow};
use backcord_core::{
    application::{FAVORITE_CATEGORY, Navigation},
    network::Network,
};

/// The preview as a Discord account's, whose conversations may be in the
/// Favorites: a channel and a DM.
fn account() -> (App, tempfile::TempDir, String, String) {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        state.preview = false;
        state.account = Some("1".into());
        for room in &mut state.rooms {
            Arc::make_mut(room).network = Network::Discord;
        }
    });
    let state = app.client.state();
    let pick = |direct: bool| {
        state
            .rooms
            .iter()
            .find(|room| room.direct == direct && !room.request && !room.voice)
            .map(|room| room.id.clone())
            .expect("a conversation")
    };
    let (channel, dm) = (pick(false), pick(true));
    (app, folder, channel, dm)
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

fn menu(app: &mut App, place: &str) {
    let _ = app.update(Message::Side(Event::Menu(
        place.to_owned(),
        Point::new(200.0, 200.0),
    )));
    // A long menu folds its rows under More; open every fold.
    crate::menu_folds::unfold_all(app);
}

fn listed(app: &App) -> Vec<String> {
    app.sidebar
        .rows
        .iter()
        .filter(|row| matches!(row, SideRow::Room(_) | SideRow::DmFolder { .. }))
        .map(SideRow::key)
        .collect()
}

#[test]
fn favorites_are_added_from_a_menu_and_open_from_the_rail() {
    let (mut app, _folder, channel, dm) = account();
    let starred = |app: &App| {
        app.rail
            .items
            .iter()
            .any(|item| item.kind == crate::rail::Kind::Favorites)
    };
    assert!(!starred(&app), "none yet");
    for room in [&channel, &dm] {
        menu(&mut app, room);
        choose(&mut app, "Add to Favorites");
    }
    assert!(starred(&app));
    let _ = app.update(Message::Rail(crate::rail::Event::Favorites));
    assert_eq!(app.client.state().navigation, Navigation::Favorites);
    assert_eq!(listed(&app), [channel.clone(), dm.clone()]);
    assert_eq!(
        app.sidebar.header.name, "Favorites",
        "the header names them"
    );
    // One opens there.
    let _ = app.update(Message::Side(Event::Select(dm.clone())));
    assert_eq!(app.client.state().navigation, Navigation::Favorites);
    assert_eq!(app.client.state().selected.as_ref(), Some(&dm));

    menu(&mut app, &channel);
    choose(&mut app, "Remove from Favorites");
    menu(&mut app, &dm);
    choose(&mut app, "Remove from Favorites");
    assert!(listed(&app).is_empty());
    assert!(matches!(
        app.sidebar.rows.as_slice(),
        [SideRow::Empty(
            "Right-click any channel or DM and add to your Favorites for quick access."
        )]
    ));
}

/// A category being made goes with Escape, row and all, and is made by
/// opening a conversation once it has a name.
#[test]
fn a_category_being_made_goes_with_escape_and_is_kept_by_a_click() {
    let (mut app, _folder, _channel, dm) = account();
    menu(&mut app, &dm);
    choose(&mut app, "Add to Favorites");
    let _ = app.update(Message::Rail(crate::rail::Event::Favorites));
    let _ = app.update(Message::Side(Event::Header));
    choose(&mut app, "Create Category");
    assert_eq!(listed(&app).len(), 2, "the DM and the row being named");
    let _ = app.update(Message::Side(Event::FolderNameLeft));
    assert_eq!(listed(&app), std::slice::from_ref(&dm));

    let _ = app.update(Message::Side(Event::Header));
    choose(&mut app, "Create Category");
    let _ = app.update(Message::Side(Event::FolderName("Games".into())));
    let _ = app.update(Message::Side(Event::Select(dm)));
    assert_eq!(app.sidebar.renaming, None);
    let made = &app.client.state().favorites;
    assert!(
        made.iter()
            .any(|item| item.category && item.name == "Games")
    );
}

#[test]
fn a_category_is_named_in_place_filled_by_dragging_and_deleted() {
    let (mut app, _folder, channel, dm) = account();
    for room in [&channel, &dm] {
        menu(&mut app, room);
        choose(&mut app, "Add to Favorites");
    }
    let _ = app.update(Message::Rail(crate::rail::Event::Favorites));
    // The header's menu makes one, named where it shows.
    let _ = app.update(Message::Side(Event::Header));
    assert_eq!(labels(&app), ["Create Category"]);
    choose(&mut app, "Create Category");
    assert_eq!(
        listed(&app).last().map(String::as_str),
        Some(crate::sidebar::favorites::NEW_CATEGORY)
    );
    let _ = app.update(Message::Side(Event::FolderName("Games".into())));
    let _ = app.update(Message::Side(Event::FolderRenamed));
    let category = app
        .client
        .state()
        .favorites
        .iter()
        .find(|item| item.category)
        .expect("made")
        .clone();
    assert_eq!(category.name, "Games");
    let place = format!("{FAVORITE_CATEGORY}{}", category.id);
    assert_eq!(listed(&app), [channel.clone(), dm.clone(), place.clone()]);

    // The DM dragged onto it goes in; the channel, onto the DM, before it.
    for (room, onto) in [
        (&dm, DmTarget::Folder(place.clone())),
        (&channel, DmTarget::Room(dm.clone())),
    ] {
        let _ = app.update(Message::Arrange(Drag::TakeDm(room.clone())));
        let over = Point::new(crate::rail::WIDTH + 100.0, app.shell.frame.height / 2.0);
        let _ = app.update(Message::Arrange(Drag::At(over)));
        let _ = app.update(Message::Arrange(Drag::OntoDm(onto, true)));
        let _ = app.update(Message::Arrange(Drag::Drop));
    }
    assert_eq!(listed(&app), [place.clone(), channel.clone(), dm.clone()]);
    let in_folder = |app: &App, room: &str| {
        app.sidebar.rows.iter().any(|row| {
            matches!(row, SideRow::Room(listed) if listed.id == room && listed.folder.as_deref() == Some(place.as_str()))
        })
    };
    assert!(in_folder(&app, &channel) && in_folder(&app, &dm));

    // Folded, it hides what it holds but the one open.
    let _ = app.update(Message::Side(Event::Select(dm.clone())));
    let _ = app.update(Message::Side(Event::ToggleFolder(place.clone())));
    assert_eq!(listed(&app), [place.clone(), dm.clone()]);

    menu(&mut app, &place);
    choose(&mut app, "Rename Category");
    let _ = app.update(Message::Side(Event::FolderName("Friends".into())));
    let _ = app.update(Message::Side(Event::FolderRenamed));
    assert_eq!(
        app.client
            .state()
            .favorite_category(&place)
            .map(|c| c.name.clone()),
        Some("Friends".into())
    );
    // Deleting it asks first, as Discord does.
    menu(&mut app, &place);
    choose(&mut app, "Delete Category");
    assert!(app.client.state().favorite_category(&place).is_some());
    app.win.menu = None;
    assert!(shows(
        &app,
        "Are you sure you want to delete Friends? This cannot be undone."
    ));
    let _ = app.update(Message::FavoriteDialog(Dialog::Close));
    assert!(app.client.state().favorite_category(&place).is_some());
    menu(&mut app, &place);
    choose(&mut app, "Delete Category");
    let _ = app.update(Message::FavoriteDialog(Dialog::Done));
    assert!(app.favorite_dialog.is_none());
    assert_eq!(listed(&app), [channel, dm]);
}

#[test]
fn a_favorite_is_given_a_nickname_from_its_menu() {
    let (mut app, _folder, channel, _dm) = account();
    menu(&mut app, &channel);
    choose(&mut app, "Add to Favorites");
    menu(&mut app, &channel);
    assert!(!labels(&app).iter().any(|label| label == "Change nickname"));
    let _ = app.update(Message::Rail(crate::rail::Event::Favorites));
    let name = |app: &App| {
        app.sidebar.rows.iter().find_map(|row| match row {
            SideRow::Room(row) if row.id == channel => Some(row.name.clone()),
            _ => None,
        })
    };
    let own = name(&app).expect("listed");
    menu(&mut app, &channel);
    choose(&mut app, "Change nickname");
    app.win.menu = None;
    assert!(shows(&app, "Nickname"));
    let _ = app.update(Message::FavoriteDialog(Dialog::Name("Base".into())));
    let _ = app.update(Message::FavoriteDialog(Dialog::Done));
    assert_eq!(name(&app).as_deref(), Some("Base"));

    // It opens on the nickname; emptied, the channel has its own name again.
    menu(&mut app, &channel);
    choose(&mut app, "Change nickname");
    assert!(matches!(
        &app.favorite_dialog,
        Some(Shown::Nickname { typed, .. }) if typed == "Base"
    ));
    let _ = app.update(Message::FavoriteDialog(Dialog::Name(String::new())));
    let _ = app.update(Message::FavoriteDialog(Dialog::Done));
    assert_eq!(name(&app), Some(own));
}
