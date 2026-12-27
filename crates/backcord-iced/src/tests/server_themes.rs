//! A server's own theme ("Theme here"): shown while in it, soft, and never
//! kept as the theme chosen.

use backcord_core::{
    application::{Action, Navigation},
    theme::{BACKDOOR, Custom},
};
use iced::Task;

use super::{
    preview,
    settings::{open, stored},
};
use crate::{
    app::{App, Message},
    controls::Check,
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
}

fn give(app: &mut App, server: &str, theme: &str) {
    let _ = crate::server_themes::menu_act(app, &format!("{theme}|{server}"), Task::none());
}

/// The preview in the DMs, its usual theme Discord Phoenix, and the co-op
/// server with Discord Light of its own.
fn with_light_coop() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    assert!(app.choose_theme("discord"));
    go(&mut app, None);
    give(&mut app, COOP, "discord-light");
    assert_eq!(app.theme.id, "discord", "not there");
    (app, folder)
}

#[test]
fn a_server_shows_its_own_theme_and_the_usual_one_is_never_written_over() {
    let (mut app, folder) = with_light_coop();
    go(&mut app, Some(COOP));
    assert_eq!(app.theme.id, "discord-light");
    assert_eq!(app.themes.chosen_id(), "discord");
    let kept = stored(&folder);
    assert_eq!(kept["theme"], "discord");
    assert_eq!(kept["server_themes"][COOP], "discord-light");
    go(&mut app, Some(FRIENDS));
    assert_eq!(app.theme.id, "discord", "another server's is the usual one");
    go(&mut app, Some(COOP));
    go(&mut app, None);
    assert_eq!(app.theme.id, "discord", "nor in the DMs");
    // The usual one again, for good.
    go(&mut app, Some(COOP));
    give(&mut app, COOP, "");
    assert_eq!(app.theme.id, "discord");
    assert!(app.layout.server_themes.is_empty());
}

/// The veil comes down once the server shows; servers gone through under it
/// change nothing, and one entered as it lifts has the next.
#[test]
fn hopping_through_servers_turns_the_theme_once_for_the_last() {
    let (mut app, _folder) = with_light_coop();
    give(&mut app, FRIENDS, "frost-blue");
    let veil = || Message::Shell(crate::shell::Event::ThemeVeil);
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    go(&mut app, Some(COOP));
    assert_eq!(app.theme.id, "discord", "until it's covered");
    assert!(app.theme_veil.is_some());
    go(&mut app, Some(FRIENDS));
    assert_eq!(app.theme.id, "discord");
    let _ = app.update(veil());
    assert_eq!(app.theme.id, "frost-blue", "the last one's");
    go(&mut app, None);
    assert_eq!(app.theme.id, "frost-blue", "it still lifts");
    let _ = app.update(veil());
    assert!(app.theme_veil.is_some(), "and comes down again");
    let _ = app.update(veil());
    assert_eq!(app.theme.id, "discord");
    let _ = app.update(veil());
    assert!(app.theme_veil.is_none(), "at rest");
    come::set_arrivals(false);
}

/// Left before the veil is down, it lifts from there and nothing turns; the
/// step asked for as it fell doesn't end it.
#[test]
fn a_server_left_at_once_lifts_the_veil_and_turns_nothing() {
    let (mut app, _folder) = with_light_coop();
    let veil = || Message::Shell(crate::shell::Event::ThemeVeil);
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    go(&mut app, Some(COOP));
    assert!(app.theme_veil.is_some());
    go(&mut app, None);
    let _ = app.update(veil());
    assert_eq!(app.theme.id, "discord", "never turned");
    assert!(app.theme_veil.is_some(), "it still lifts");
    let _ = app.update(veil());
    assert!(app.theme_veil.is_none(), "at rest");
    assert_eq!(app.theme.id, "discord");
    come::set_arrivals(false);
}

#[test]
fn the_usual_theme_changes_under_a_servers_own() {
    let (mut app, folder) = with_light_coop();
    go(&mut app, Some(COOP));
    // By the hour or with Windows, without a veil: there's nothing to see.
    let _ = app.turn_theme_softly("frost-blue");
    assert!(app.theme_veil.is_none());
    assert_eq!(app.theme.id, "discord-light");
    assert_eq!(stored(&folder)["theme"], "frost-blue");
    // By hand, it says where it shows.
    app.client.app.state.notice = None;
    assert!(app.choose_theme("backdoor"));
    assert_eq!(app.theme.id, "discord-light");
    assert!(app.client.state().notice.is_some());
    go(&mut app, None);
    assert_eq!(app.theme.id, "backdoor");
}

/// Its colours and icons alone: Terminal's layout and face come and go with
/// the theme chosen.
#[test]
fn a_servers_theme_changes_neither_the_layout_nor_the_face() {
    use backcord_iced_kit::fonts::UiFace;
    let (mut app, _folder) = with_light_coop();
    assert_eq!(crate::app::CHOSEN_FACE.get(), UiFace::Figtree);
    give(&mut app, COOP, "terminal");
    go(&mut app, Some(COOP));
    assert_eq!(app.theme.id, "terminal");
    assert!(!crate::terminal::on(&app.theme) && !crate::terminal::active());
    assert_eq!(crate::app::CHOSEN_FACE.get(), UiFace::Figtree);
    assert!(app.choose_theme("terminal"));
    assert!(crate::terminal::active(), "chosen, it brings them");
    give(&mut app, COOP, "discord-light");
    assert_eq!(app.theme.id, "discord-light");
    assert!(crate::terminal::active(), "and they stay");
    go(&mut app, None);
    assert!(app.choose_theme("discord"));
    assert!(!crate::terminal::active());
}

#[test]
fn a_deleted_theme_leaves_the_servers_that_had_it() {
    let (mut app, folder) = with_light_coop();
    app.themes.custom.push(Custom {
        id: "custom:1".into(),
        name: "Paper".into(),
        base: "backdoor",
        theme: BACKDOOR,
    });
    give(&mut app, COOP, "custom:1");
    go(&mut app, Some(COOP));
    assert_eq!(app.theme.id, "custom:1");
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::Edit("custom:1".into())));
    for _ in 0..2 {
        let _ = app.update(appearance_event(ThemeEvent::Delete));
    }
    assert!(app.themes.custom.is_empty());
    assert_eq!(app.theme.id, "discord");
    assert!(app.layout.server_themes.is_empty());
    assert_eq!(stored(&folder)["server_themes"], serde_json::json!({}));
}

#[test]
fn a_servers_menu_offers_every_theme_and_ticks_its_own() {
    let (mut app, _folder) = with_light_coop();
    let row = crate::server_themes::row(&app, COOP);
    assert_eq!(row.label, "Theme here");
    let themes = backcord_core::theme::BUILT_IN.len();
    assert_eq!(row.submenu.len(), themes + 1);
    let ticked = |row: &crate::menus::MenuRow| -> Vec<String> {
        row.submenu
            .iter()
            .filter(|choice| choice.check == Check::Current)
            .map(|choice| choice.key.clone())
            .collect()
    };
    assert_eq!(ticked(&row), ["discord-light|coop"]);
    let other = crate::server_themes::row(&app, FRIENDS);
    assert_eq!(ticked(&other), ["|friends"]);
    // It's in the menu itself.
    let at = iced::Point::new(10.0, 10.0);
    let _ = crate::place_menus::open_place_menu(&mut app, COOP, at, false);
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("the server's menu");
    assert!(menu.rows.iter().any(|row| row.label == "Theme here"));
}

/// Themes' Remove and Reset put the usual theme back at once.
#[test]
fn themes_takes_a_servers_theme_off() {
    let (mut app, folder) = with_light_coop();
    give(&mut app, FRIENDS, "frost-blue");
    go(&mut app, Some(COOP));
    open(&mut app, Section::Appearance);
    let remove = ThemeEvent::ServerTheme(Some(COOP.into()));
    let _ = app.update(appearance_event(remove));
    assert_eq!(app.theme.id, "discord");
    assert_eq!(app.layout.server_themes.len(), 1);
    let _ = app.update(appearance_event(ThemeEvent::ServerTheme(None)));
    assert_eq!(stored(&folder)["server_themes"], serde_json::json!({}));
}
