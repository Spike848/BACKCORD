//! The first steps (`first_steps.rs`): once, for a new person, after the
//! first sign-in; skipped at once, kept as seen, and never for someone who
//! has BACKCORD already.

use iced::keyboard::{Key, Modifiers, key};

use super::{change, interact, local, preview, shows, start};
use crate::{
    app::{App, Message},
    first_steps::{DUE, Event, SEEN},
    layout::Layout,
};

fn folder() -> tempfile::TempDir {
    tempfile::tempdir_in(local()).expect("a folder")
}

/// A new BACKCORD on `folder` whose person has just signed in.
fn signed_in(folder: &tempfile::TempDir) -> App {
    let mut app = start(folder, false);
    app.layout.first_guide = Some(DUE.into());
    let _ = app.update(Message::Report);
    assert!(app.first_steps.is_none(), "nobody has signed in yet");
    change(&mut app, |state| state.account = Some("1".into()));
    let _ = app.update(Message::Report);
    app
}

fn kept(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    let bytes = std::fs::read(folder.path().join("layout.json")).expect("the layout");
    serde_json::from_slice::<serde_json::Value>(&bytes).expect("JSON")["first_guide"].clone()
}

#[test]
fn only_a_new_backcord_has_them_due() {
    let new = folder();
    let due = |folder: &tempfile::TempDir| Layout::open(folder.path(), "1.0.0").first_guide;
    assert_eq!(due(&new).as_deref(), Some(DUE));
    crate::layout::flush(new.path());
    assert_eq!(due(&new).as_deref(), Some(DUE), "still, before signing in");

    let old = folder();
    std::fs::write(old.path().join("layout.json"), r#"{"theme": "sakura"}"#).expect("written");
    assert_eq!(due(&old), None, "who has used BACKCORD already");

    let lost = folder();
    std::fs::write(lost.path().join("layout.json.unread"), "{").expect("written");
    assert_eq!(due(&lost), None, "whose settings were lost");
}

#[test]
fn they_show_after_the_first_sign_in_and_once() {
    let folder = folder();
    let mut app = signed_in(&folder);
    for (title, next) in [
        ("Choose your look", "Next"),
        ("What others see", "Next"),
        ("How you speak in calls", "Next"),
        ("Find any function here", "Done"),
    ] {
        assert!(shows(&app, title), "{title}");
        interact(&mut app, |ui| {
            ui.click(next).expect("its button");
        });
    }
    assert!(app.first_steps.is_none());
    assert_eq!(kept(&folder), SEEN);
    let _ = app.update(Message::Report);
    assert!(app.first_steps.is_none(), "not again");
    assert_eq!(
        Layout::open(folder.path(), "1.0.0").first_guide.as_deref(),
        Some(SEEN),
        "nor at the next start"
    );
}

#[test]
fn any_step_skips_them_for_good() {
    let first = folder();
    let mut app = signed_in(&first);
    interact(&mut app, |ui| {
        ui.click("Skip").expect("the button");
    });
    assert!(app.first_steps.is_none());
    assert_eq!(kept(&first), SEEN);

    let second = folder();
    let mut app = signed_in(&second);
    let _ = app.update(Message::FirstSteps(Event::Next));
    let _ = app.update(Message::FirstSteps(Event::Back));
    assert!(shows(&app, "Choose your look"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Modifiers::empty(),
    ));
    assert!(app.first_steps.is_none(), "as Escape does");
    assert_eq!(kept(&second), SEEN);
}

#[test]
fn what_they_change_is_changed_as_settings_does() {
    let folder = folder();
    let mut app = signed_in(&folder);
    let _ = app.update(Message::FirstSteps(Event::Theme("discord".into())));
    assert_eq!(app.themes.chosen_id(), "discord");
    let _ = app.update(Message::FirstSteps(Event::Next));
    interact(&mut app, |ui| {
        ui.click("Silent Typing").expect("the switch");
    });
    assert_eq!(app.layout.prefs.share_typing, Some(true));
    assert!(app.first_steps.is_some(), "still there");

    // The last one's button opens Settings.
    let _ = app.update(Message::FirstSteps(Event::Search));
    assert!(app.win.settings.is_open());
    assert_eq!(kept(&folder), SEEN);
}

#[test]
fn the_preview_never_shows_them() {
    let (mut app, _folder) = preview();
    app.layout.first_guide = Some(DUE.into());
    let _ = app.update(Message::Report);
    assert!(app.first_steps.is_none());
}
