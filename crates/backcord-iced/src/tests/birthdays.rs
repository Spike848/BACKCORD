//! Birthdays in the window: the plug-in's settings list the ones written,
//! with their Remove and when to be reminded, and nothing waits while it's
//! off.

use backcord_core::application::{Action, Birthday, ShelfInput};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    settings::{Event, Extra, Section},
};

fn settings(app: &mut App, event: Event) {
    let _ = app.update(Message::Settings(event));
}

/// The preview with Birthdays on and `user`'s written, its settings open.
fn opened(user: &str) -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    app.layout
        .prefs
        .people_plus
        .insert("birthdays".into(), true);
    app.client.dispatch(Action::Shelf(ShelfInput::Birthday {
        user: user.into(),
        day: Birthday::parse("04/05"),
    }));
    settings(&mut app, Event::Open(Section::Extras));
    settings(&mut app, Event::Extra(Some(Extra::Birthdays)));
    (app, folder)
}

#[test]
fn the_settings_list_the_birthdays_and_remove_one() {
    // Nobody the preview knows: their id stands for the name.
    let (mut app, _folder) = opened("77001");
    assert!(shows(&app, "77001") && shows(&app, "Also a week before"));
    interact(&mut app, |ui| {
        ui.click("Remove").expect("its button");
    });
    assert!(
        app.client
            .state()
            .bookmarks
            .shelf
            .birthday("77001")
            .is_none()
    );
    assert!(!shows(&app, "77001"));
    let none = "None yet. Choose Birthday in a person's menu to write theirs.";
    assert!(shows(&app, none));
}

#[test]
fn a_profile_says_it_only_while_the_plug_in_is_on() {
    let (mut app, _folder) = opened("77001");
    assert!(crate::birthdays::on_profile(app.ctx(), "77001").is_some());
    assert!(crate::birthdays::on_profile(app.ctx(), "77002").is_none());
    app.layout.prefs.people_plus.clear();
    assert!(crate::birthdays::on_profile(app.ctx(), "77001").is_none());
    assert!(crate::birthdays::subscription(&app).is_none());
}
