//! Quiet Chats Folder (`quiet_chats.rs`): the muted and quiet DMs in a
//! folder at the list's end, worked out and never kept.

use std::sync::Arc;

use backcord_core::application::{Action, Navigation};

use super::{change, preview};
use crate::{
    app::{App, Message},
    arrange::DmTarget,
    quiet_chats::{FOLDER, days},
    settings::place_tools_page::{PlaceTools, QUIET_DAYS},
    sidebar::{Event, SideRow},
};

/// The DM home with one that isn't open muted and mentioning this account,
/// and which.
fn dm_home() -> (App, tempfile::TempDir, String) {
    let (mut app, folder) = preview();
    let mut muted = String::new();
    change(&mut app, |state| {
        state.preview = false;
        state.navigation = Navigation::DirectMessages;
        let selected = state.selected.clone();
        let pinned = state.pinned.clone();
        let room = state
            .rooms
            .iter_mut()
            .find(|room| {
                room.direct
                    && !room.request
                    && room.people.is_empty()
                    && Some(&room.id) != selected.as_ref()
                    && !pinned.contains(&room.id)
            })
            .expect("a DM");
        let room = Arc::make_mut(room);
        room.muted = true;
        room.mentions = 2;
        muted.clone_from(&room.id);
    });
    (app, folder, muted)
}

fn turn_on(app: &mut App) {
    let on = PlaceTools::QuietChats.key().to_owned();
    app.layout.prefs.ms1_on.insert(on, true);
    let _ = app.sync();
}

fn keys(app: &App) -> Vec<String> {
    app.sidebar.rows.iter().map(SideRow::key).collect()
}

/// Where the folder's heading is.
fn heading(app: &App) -> Option<usize> {
    app.sidebar
        .rows
        .iter()
        .position(|row| matches!(row, SideRow::DmFolder { id, .. } if id == FOLDER))
}

#[test]
fn a_muted_dm_goes_in_the_folder_and_nothing_else_changes() {
    let (mut app, _folder, muted) = dm_home();
    assert!(keys(&app).contains(&muted));
    assert_eq!(heading(&app), None, "off at first");
    turn_on(&mut app);
    assert!(!keys(&app).contains(&muted), "folded");
    let at = heading(&app).expect("its heading");
    let SideRow::DmFolder { count, badge, .. } = &app.sidebar.rows[at] else {
        panic!("a folder");
    };
    assert!(*count >= 1);
    assert!(!badge.is_empty(), "its mentions show on the heading");
    assert!(app.client.state().dm_folders.is_empty(), "never kept");

    let toggle = || Message::Side(Event::ToggleFolder(FOLDER.into()));
    let _ = app.update(toggle());
    let place = keys(&app).iter().position(|key| *key == muted);
    assert!(place > heading(&app), "under it");
    let _ = app.update(toggle());
    assert!(!keys(&app).contains(&muted));
}

/// Folding thousands builds no more rows on their way out than a view holds.
#[test]
fn a_big_folder_folds_without_building_every_row() {
    use crate::widgets::motion::set_phoenix;
    let (mut app, _folder, muted) = dm_home();
    change(&mut app, |state| {
        let room = state.rooms.iter().find(|room| room.id == muted);
        let room = (**room.expect("the DM")).clone();
        for index in 0..2000 {
            let mut room = room.clone();
            room.id = format!("quiet-{index}");
            state.rooms.push(Arc::new(room));
        }
    });
    set_phoenix(true);
    turn_on(&mut app);
    let toggle = || Message::Side(Event::ToggleFolder(FOLDER.into()));
    let _ = app.update(toggle());
    assert!(app.sidebar.rows.len() > 2000);
    let _ = app.update(toggle());
    assert!(app.sidebar.rows.len() < 100);
    let (_, went) = app.sidebar.dms.changed();
    assert!((1..=20).contains(&went.len()), "{}", went.len());
    set_phoenix(false);
}

#[test]
fn a_pinned_dm_stays_out_and_a_drop_on_the_folder_does_nothing() {
    let (mut app, _folder, muted) = dm_home();
    turn_on(&mut app);
    let onto = DmTarget::Folder(FOLDER.into());
    let _ = crate::sidebar::folders::drop_dms(&mut app, vec![muted.clone()], onto);
    assert!(app.client.state().dm_folders.is_empty());
    assert!(!keys(&app).contains(&muted));
    app.client.dispatch(Action::Pin {
        room: muted.clone(),
        pinned: true,
    });
    let _ = app.sync();
    assert!(keys(&app).contains(&muted), "pinned, it's at the top");
}

#[test]
fn the_days_are_one_of_those_offered() {
    let (mut app, _folder) = preview();
    let mut set = |many: &str| {
        let kept = &mut app.layout.prefs.ms1_text;
        kept.insert(QUIET_DAYS.into(), many.into());
        days(&app.layout.prefs)
    };
    assert_eq!(set("180"), 180);
    assert_eq!(set("0"), 90);
    assert_eq!(set(""), 90);
}
