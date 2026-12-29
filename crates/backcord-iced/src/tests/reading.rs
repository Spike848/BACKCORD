//! Reading mode (`reading.rs`): F9 in and out, what it hides, its zoom, and
//! that nothing of it is kept.

use backcord_core::application::{Action, Navigation};
use iced::{
    Size,
    keyboard::{Key, Modifiers, key::Named},
};

use super::{preview, shows};
use crate::{
    app::{App, Message, focus::list_shown},
    reading::Event,
    widgets::{come, motion, press::Listed},
};

/// What `layout.json` has once what waits is in it.
fn written(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|layout| serde_json::from_slice(&layout).ok())
        .unwrap_or_default()
}

fn f9(app: &mut App) {
    let _ = app.update(Message::Key(Key::Named(Named::F9), Modifiers::empty()));
}

#[test]
fn f9_shows_the_conversation_alone_and_larger_and_back() {
    let (mut app, folder) = preview();
    let before = app.shell.zoom;
    let kept = written(&folder);
    assert!(crate::header::members_shown(&app));
    f9(&mut app);
    assert!(app.layout.reading.on);
    assert_eq!(crate::conversation::navigation(&app.layout), 0.0);
    assert!(crate::conversation::hides_card(&app.layout));
    assert!(!crate::header::members_shown(&app));
    for list in [Listed::Servers, Listed::Channels, Listed::Members] {
        assert!(!list_shown(&app, list), "F6 passes over {list:?}");
    }
    assert!(app.shell.zoom > before * 1.2, "{}", app.shell.zoom);
    // It draws.
    let _ = shows(&app, "anything");
    f9(&mut app);
    assert!(!app.layout.reading.on);
    assert!((app.shell.zoom - before).abs() < f32::EPSILON);
    assert!(crate::conversation::navigation(&app.layout) > 0.0);
    assert!(crate::header::members_shown(&app));
    assert_eq!(written(&folder), kept, "nothing of it is written");
}

#[test]
fn reading_mode_is_off_again_at_the_next_start() {
    let (mut app, folder) = preview();
    f9(&mut app);
    assert!(app.layout.reading.on);
    crate::layout::flush(folder.path());
    let layout = crate::layout::Layout::read(folder.path());
    assert!(!layout.reading.on);
    assert_eq!(layout.zoom, app.layout.zoom);
}

#[test]
fn a_zoom_step_while_reading_goes_with_it() {
    let (mut app, folder) = preview();
    let before = app.shell.zoom;
    f9(&mut app);
    let _ = app.zoom_step(backcord_core::zoom::Step::Out);
    assert!(written(&folder).get("zoom").is_none());
    assert_eq!(app.layout.zoom, None);
    f9(&mut app);
    assert!((app.shell.zoom - before).abs() < f32::EPSILON);
    // Out of it a step is kept as ever.
    let _ = app.zoom_step(backcord_core::zoom::Step::Out);
    assert_eq!(app.layout.zoom, Some(app.shell.zoom));
}

/// Its text is as large as the window's room allows, never past it.
#[test]
fn a_small_window_reads_no_larger_than_it_has_room() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
        800.0, 560.0,
    ))));
    let before = app.shell.zoom;
    f9(&mut app);
    assert!(app.layout.reading.on);
    assert!(app.shell.zoom < before * 1.2);
    f9(&mut app);
    assert!((app.shell.zoom - before).abs() < f32::EPSILON);
}

#[test]
fn the_member_list_opened_while_reading_isnt_kept() {
    let (mut app, folder) = preview();
    // Room enough for it beside the chat, however large.
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
        1800.0, 1000.0,
    ))));
    f9(&mut app);
    assert!(!crate::header::members_shown(&app));
    let _ = app.update(Message::Members(crate::members::Event::Toggle));
    assert!(crate::header::members_shown(&app));
    let _ = app.update(Message::Members(crate::members::Event::Toggle));
    assert!(!crate::header::members_shown(&app));
    f9(&mut app);
    assert!(crate::header::members_shown(&app), "as before");
    assert!(written(&folder).get("members_hidden").is_none());
}

#[test]
fn a_profile_opened_while_reading_is_as_it_was_after() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
        1800.0, 1000.0,
    ))));
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let toggle = || Message::Profile(crate::profile::Event::TogglePanel);
    // Hidden by hand before.
    let _ = app.update(toggle());
    let kept = written(&folder);
    f9(&mut app);
    let _ = app.update(toggle());
    assert!(crate::profile::panel_shown(&app));
    let _ = app.update(toggle());
    assert!(!crate::profile::panel_shown(&app));
    f9(&mut app);
    assert!(!crate::profile::panel_shown(&app));
    assert_eq!(written(&folder), kept);
}

#[test]
fn it_turns_under_a_veil_and_pressed_again_at_once_doesnt_turn() {
    let (mut app, _folder) = preview();
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    let step = |count| Message::Reading(Event::Step(count));
    f9(&mut app);
    assert!(!app.layout.reading.on, "until it's covered");
    assert!(crate::reading::veil(&app).is_some());
    let _ = app.update(step(1));
    assert!(app.layout.reading.on);
    let _ = app.update(step(1));
    assert!(
        crate::reading::veil(&app).is_some(),
        "an old step ends nothing"
    );
    let _ = app.update(step(2));
    assert!(crate::reading::veil(&app).is_none(), "at rest");
    // Twice in a row: the veil goes back up and nothing changed.
    f9(&mut app);
    f9(&mut app);
    let _ = app.update(step(3));
    assert!(app.layout.reading.on);
    let _ = app.update(step(4));
    assert!(app.layout.reading.on);
    assert!(crate::reading::veil(&app).is_none());
    come::set_arrivals(false);
}

/// A key held down is told again and again: it's one press.
#[test]
fn f9_held_is_one_press() {
    assert!(crate::shortcuts::once(&Key::Named(Named::F9)));
    assert!(!crate::shortcuts::once(&Key::Named(Named::ArrowDown)));
}
