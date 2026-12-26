//! Side by Side: Open beside in the menus, the conversation it keeps at the
//! right of the open one, and when that folds away.

use backcord_core::application::Action;
use iced::{Point, Size, widget::Id};

use super::{interact, preview, shows, start};
use crate::{
    app::{App, Message},
    thread::{self, Event},
};

const LABEL: &str = "Open beside";
/// The last message of the preview's #games.
const GAMES: &str = "Something co-op. I'm open to suggestions.";

fn turn_on(app: &mut App) {
    let card = crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .find(|switch| switch.name == "Side by Side")
        .expect("its card");
    assert!(!card.on, "off until turned on");
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(card.flip)));
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        iced::keyboard::Modifiers::empty(),
    ));
    assert!(app.win.settings.get().is_none(), "Settings closed");
}

fn size(app: &mut App, width: f32, height: f32) {
    app.shell.frame = Size::new(width, height);
    crate::window_bar::fit_window(app);
    let _ = crate::split::settle(app);
}

/// Opens `room` wherever it's listed: `SelectRoom` takes only one of the
/// server, or the DMs, on screen.
fn select(app: &mut App, room: &str) {
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    let _ = crate::split::settle(app);
}

fn row(app: &mut App, room: &str) -> Option<usize> {
    let _ = crate::place_menus::open_place_menu(app, room, Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(app);
    let menu = app.win.menu.as_ref().expect("a menu");
    menu.rows.iter().position(|row| row.label == LABEL)
}

/// The preview's #general with #games beside it, opened from its menu.
fn split() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    size(&mut app, 1600.0, 900.0);
    select(&mut app, "general");
    turn_on(&mut app);
    let at = row(&mut app, "games").expect("its row");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    let _ = crate::split::settle(&mut app);
    (app, folder)
}

fn beside(app: &App) -> Option<&str> {
    let aside = app.client.state().aside.as_ref();
    aside.map(|aside| aside.room.as_str())
}

#[test]
fn open_beside_is_in_the_menus_of_what_may_show_there() {
    let (mut app, _folder) = preview();
    size(&mut app, 1600.0, 900.0);
    select(&mut app, "general");
    assert_eq!(row(&mut app, "games"), None, "off");
    turn_on(&mut app);
    assert!(row(&mut app, "games").is_some());
    assert_eq!(row(&mut app, "general"), None, "the one open");
    assert_eq!(row(&mut app, "riley"), None, "a DM beside a channel");
    select(&mut app, "sam");
    assert!(row(&mut app, "riley").is_some(), "a DM beside a DM");
    size(&mut app, 800.0, 600.0);
    assert_eq!(row(&mut app, "riley"), None, "no room");
}

#[test]
fn two_conversations_show_and_each_is_written_in() {
    let (mut app, _folder) = split();
    assert_eq!(beside(&app), Some("games"));
    assert!(shows(&app, GAMES));
    assert!(shows(&app, "Nice, let's get a game going."));
    interact(&mut app, |ui| {
        ui.click(Id::new(thread::COMPOSER)).expect("its composer");
        ui.typewrite("chess");
    });
    assert_eq!(app.client.state().aside_draft(), "chess");
    assert!(app.composer.draft.is_empty(), "the open one's stays");
    let _ = app.update(Message::Thread(Event::Close));
    let _ = crate::split::settle(&mut app);
    assert_eq!(beside(&app), None);
    assert!(app.aside.is_none(), "its rows go");
    assert!(app.layout.split_chat_room.is_none());
    assert!(!shows(&app, GAMES));
}

#[test]
fn it_takes_half_until_dragged_and_leaves_a_threads_width() {
    let (mut app, folder) = split();
    let half = crate::conversation::column_width(app.window.width, &app.layout) / 2.0;
    assert_eq!(thread::aside_width(&app), half);
    let _ = app.update(Message::Thread(Event::Resize(60.0)));
    let _ = app.update(Message::Thread(Event::Resized));
    assert_eq!(thread::aside_width(&app), half - 60.0);
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.split_chat_width, Some(half - 60.0));
    assert_eq!(kept.aside_width, None);
    let _ = app.update(Message::Thread(Event::ResetWidth));
    assert_eq!(thread::aside_width(&app), half);
}

#[test]
fn it_fits_a_small_window_and_folds_in_a_smaller_one() {
    let (mut app, _folder) = split();
    size(&mut app, 1000.0, 680.0);
    assert_eq!(beside(&app), Some("games"));
    let column = crate::conversation::column_width(app.window.width, &app.layout);
    let width = thread::aside_width(&app);
    assert!(
        width >= 320.0 && column - width >= 200.0,
        "{width} of {column}"
    );
    assert!(shows(&app, GAMES));
    size(&mut app, 800.0, 600.0);
    assert_eq!(beside(&app), None);
    assert_eq!(app.layout.split_chat_room.as_deref(), Some("games"), "kept");
    size(&mut app, 1600.0, 900.0);
    assert_eq!(beside(&app), Some("games"));
}

#[test]
fn it_comes_back_at_the_next_start() {
    let (app, folder) = split();
    crate::layout::flush(folder.path());
    drop(app);
    let mut app = start(&folder, true);
    assert_eq!(app.client.state().split.as_deref(), Some("games"));
    size(&mut app, 1600.0, 900.0);
    select(&mut app, "general");
    assert_eq!(beside(&app), Some("games"));
    // Turned off, it folds.
    app.layout.prefs.split_chat = Some(false);
    let _ = crate::split::settle(&mut app);
    assert_eq!(beside(&app), None);
}

#[test]
fn a_locked_conversation_never_shows_beside() {
    let (mut app, _folder) = split();
    // A channel marked as a spoiler asks before it shows.
    super::change(&mut app, |state| {
        for room in &mut state.rooms {
            if room.id == "games" {
                std::sync::Arc::make_mut(room).mark.spoiler = true;
            }
        }
    });
    let _ = crate::split::settle(&mut app);
    assert_eq!(beside(&app), None);
    assert_eq!(row(&mut app, "games"), None);
}
