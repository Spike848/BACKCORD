//! A server's own wallpaper ("Wallpaper here"): shown while in it, under one
//! veil with its theme, and never kept as the background chosen.

use backcord_core::application::{Action, Navigation};

use super::{
    preview,
    settings::{open, stored},
};
use crate::{
    app::{App, Message},
    backdrop::{Event, file_shown, make_here_now, make_now},
    settings::{Section, ThemeEvent, appearance_event},
    widgets::{come, motion},
};

const COOP: &str = "coop";
const FRIENDS: &str = "friends";

fn go(app: &mut App, server: Option<&str>) {
    app.client.dispatch(Action::Navigate(match server {
        Some(server) => Navigation::Server(server.into()),
        None => Navigation::DirectMessages,
    }));
    let _ = app.sync();
    let _ = make_here_now(app);
}

fn picture(folder: &tempfile::TempDir, name: &str) -> String {
    let file = folder.path().join(name);
    image::RgbImage::from_pixel(32, 18, image::Rgb([40, 90, 160]))
        .save(&file)
        .expect("a picture");
    file.to_string_lossy().into_owned()
}

/// Gives `server` a wallpaper as Choose image does once it's copied in.
fn give(app: &mut App, folder: &tempfile::TempDir, server: &str) -> String {
    let name = format!("{}.png", crate::server_wallpapers::file_name(server));
    let file = picture(folder, &name);
    let picked = Event::HerePicked(server.into(), Some(Ok(file.clone())));
    let _ = app.update(Message::Backdrop(picked));
    let _ = make_here_now(app);
    file
}

/// The preview in the DMs with a background of the person's own.
fn with_usual() -> (App, tempfile::TempDir, String) {
    let (mut app, folder) = preview();
    let usual = picture(&folder, "backdrop.png");
    let _ = app.update(Message::Backdrop(Event::Picked(Some(Ok(usual.clone())))));
    make_now(&mut app);
    go(&mut app, None);
    assert_eq!(file_shown(&app), Some(usual.as_str()));
    (app, folder, usual)
}

#[test]
fn a_server_shows_its_own_wallpaper_and_the_usual_one_comes_back() {
    let (mut app, folder, usual) = with_usual();
    let coop = give(&mut app, &folder, COOP);
    assert_eq!(file_shown(&app), Some(usual.as_str()), "not there");
    go(&mut app, Some(COOP));
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    let kept = stored(&folder);
    assert_eq!(kept["backdrop"], usual.as_str(), "never written over");
    assert_eq!(kept["server_wallpapers"][COOP], "server-wallpaper-coop.png");
    assert!(kept.get("backdrop_here").is_none());
    go(&mut app, Some(FRIENDS));
    assert_eq!(file_shown(&app), Some(usual.as_str()));
    go(&mut app, Some(COOP));
    go(&mut app, None);
    assert_eq!(file_shown(&app), Some(usual.as_str()), "nor in the DMs");
}

/// With no background anywhere else, there's none once the server is left.
#[test]
fn a_server_can_be_the_only_place_with_a_background() {
    let (mut app, folder) = preview();
    go(&mut app, None);
    let coop = give(&mut app, &folder, COOP);
    let solid = app.theme.chat.a;
    assert_eq!(file_shown(&app), None);
    assert!(solid > 0.0);
    go(&mut app, Some(COOP));
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    assert_eq!(app.theme.chat.a, 0.0, "the grounds let it through");
    go(&mut app, None);
    assert_eq!(file_shown(&app), None);
    assert_eq!(app.theme.chat.a, solid, "solid again");
}

/// What's changed in Themes meanwhile is the usual one's.
#[test]
fn the_usual_background_changes_behind_a_servers_own() {
    let (mut app, folder, usual) = with_usual();
    let coop = give(&mut app, &folder, COOP);
    go(&mut app, Some(COOP));
    let _ = app.update(Message::Backdrop(Event::Remove));
    assert_eq!(app.layout.prefs.backdrop, None);
    assert_eq!(file_shown(&app), Some(coop.as_str()), "the server's stays");
    go(&mut app, None);
    assert_eq!(file_shown(&app), None);
    go(&mut app, Some(COOP));
    let again = picture(&folder, "backdrop.png");
    assert_eq!(again, usual);
    let _ = app.update(Message::Backdrop(Event::Picked(Some(Ok(again)))));
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    go(&mut app, None);
    assert_eq!(file_shown(&app), Some(usual.as_str()));
}

/// The one before shows until the new one is made and the veil is down.
#[test]
fn a_wallpaper_comes_under_the_veil_once_its_made() {
    let (mut app, folder, usual) = with_usual();
    let coop = give(&mut app, &folder, COOP);
    let veil = || Message::Shell(crate::shell::Event::ThemeVeil);
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    app.client
        .dispatch(Action::Navigate(Navigation::Server(COOP.into())));
    let _ = app.sync();
    assert!(app.theme_veil.is_none(), "it's still being made");
    let _ = make_here_now(&mut app);
    assert!(app.theme_veil.is_some());
    let _ = app.sync();
    assert_eq!(file_shown(&app), Some(usual.as_str()), "until it's covered");
    let _ = app.update(veil());
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    let _ = app.update(veil());
    assert!(app.theme_veil.is_none());
    // Left before the veil is down, it lifts and nothing changed.
    go(&mut app, None);
    assert!(app.theme_veil.is_some());
    app.client
        .dispatch(Action::Navigate(Navigation::Server(COOP.into())));
    let _ = app.sync();
    let _ = app.update(veil());
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    come::set_arrivals(false);
}

#[test]
fn a_file_that_doesnt_read_leaves_the_usual_background() {
    let (mut app, folder, usual) = with_usual();
    let coop = give(&mut app, &folder, COOP);
    std::fs::write(&coop, b"no picture").expect("written");
    go(&mut app, Some(COOP));
    assert_eq!(file_shown(&app), Some(usual.as_str()));
    let _ = app.sync();
    assert_eq!(app.layout.prefs.backdrop_here, None, "it isn't tried again");
}

#[test]
fn a_servers_menu_and_themes_take_its_wallpaper_off() {
    let (mut app, folder, usual) = with_usual();
    let label = |app: &App| -> Vec<String> {
        let row = crate::server_wallpapers::row(app, COOP);
        assert_eq!(row.label, "Wallpaper here");
        let rows = row.submenu.iter();
        rows.map(|row| row.label.to_string()).collect()
    };
    assert_eq!(label(&app), ["Choose image"]);
    let coop = give(&mut app, &folder, COOP);
    assert_eq!(label(&app), ["Choose image", "Remove"]);
    go(&mut app, Some(COOP));
    let removes = format!("remove|{COOP}");
    let _ = crate::server_wallpapers::menu_act(&mut app, &removes, iced::Task::none());
    let _ = make_here_now(&mut app);
    assert_eq!(file_shown(&app), Some(usual.as_str()));
    assert!(!std::path::Path::new(&coop).exists(), "its file goes too");
    // Themes' Reset of the server themes.
    let coop = give(&mut app, &folder, COOP);
    assert_eq!(file_shown(&app), Some(coop.as_str()));
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::ServerTheme(None)));
    let _ = make_here_now(&mut app);
    assert_eq!(file_shown(&app), Some(usual.as_str()));
    assert_eq!(stored(&folder)["server_wallpapers"], serde_json::json!({}));
    assert!(!std::path::Path::new(&coop).exists());
}
