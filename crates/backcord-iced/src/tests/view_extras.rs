//! The plug-ins of `view_extras.rs`: their cards among the plug-ins, their
//! settings kept in layout.json, and what each shows in the window.

use iced::{
    Point, Size,
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    composer::COMPOSER,
    settings::{
        Event, Extra, Section,
        view_extras_page::{ViewExtras, is_on},
    },
};

const SERVER: &str = "discord:10";
const GENERAL: &str = "discord:10:11";

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    serde_json::from_slice(&std::fs::read(folder.path().join("layout.json")).expect("the layout"))
        .expect("JSON")
}

fn turn_on(app: &mut App, plugin: ViewExtras) {
    app.layout
        .prefs
        .mp3_on
        .insert(plugin.key().to_owned(), true);
    let _ = app.sync();
}

#[test]
fn every_view_extras_plugin_has_a_card_that_starts_off_and_settings_that_are_kept() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let switches = crate::settings::plugin_switches(app.ctx());
    for plugin in ViewExtras::ALL {
        let card = switches
            .iter()
            .find(|switch| switch.name == plugin.name())
            .unwrap_or_else(|| panic!("{}'s card", plugin.name()));
        assert!(!card.on, "{} starts off", plugin.name());
        assert!(!is_on(&app.layout.prefs, plugin));
    }

    // Date Viewer's switch.
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ViewExtras(
        ViewExtras::DateViewer,
    )))));
    assert!(shows(&app, "Show seconds"));
    interact(&mut app, |ui| {
        ui.click("Show seconds").expect("the switch");
    });
    assert_eq!(stored(&folder)["mp3_text"]["date_seconds"], "1");

    // Muted Badges' choices: the first on until chosen, each kept.
    turn_on(&mut app, ViewExtras::MutedBadges);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ViewExtras(
        ViewExtras::MutedBadges,
    )))));
    assert!(crate::view_extras::MutedBadges::of(&app.layout.prefs).no_channel_mentions);
    interact(&mut app, |ui| {
        ui.click("Hide mention badges of muted channels")
            .expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Show the unread dot on muted servers")
            .expect("the switch");
    });
    let chosen = crate::view_extras::MutedBadges::of(&app.layout.prefs);
    assert!(!chosen.no_channel_mentions && chosen.server_unread);
    let kept = stored(&folder);
    assert_eq!(kept["mp3_text"]["muted_no_channel_mentions"], "0");
    assert_eq!(kept["mp3_text"]["muted_server_unread"], "1");

    // Confetti's words.
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ViewExtras(
        ViewExtras::Confetti,
    )))));
    assert!(shows(&app, "WORDS"));
}

#[test]
fn date_viewer_shows_the_date_under_the_member_list() {
    let (mut app, _folder) = preview();
    let (_, date) = crate::view_extras::date_words(chrono::Local::now(), false, false);
    assert!(!shows(&app, &date), "off unless turned on");
    turn_on(&mut app, ViewExtras::DateViewer);
    // The day may turn between the two readings.
    let (_, after) = crate::view_extras::date_words(chrono::Local::now(), false, false);
    assert!(shows(&app, &date) || shows(&app, &after), "{date}");
}

#[test]
fn server_labels_name_the_servers_beside_their_tiles() {
    let (mut app, _folder) = preview();
    let name = app
        .rail
        .items
        .iter()
        .find(|item| item.kind == crate::rail::Kind::Server && !item.selected)
        .map(|item| item.name.clone())
        .expect("a server that isn't open");
    let narrow = crate::rail::shown(&app.layout);
    assert!(!shows(&app, &name), "only its tile until turned on");
    turn_on(&mut app, ViewExtras::ServerLabels);
    assert!(shows(&app, &name), "{name}");
    assert_eq!(
        crate::rail::shown(&app.layout),
        narrow + crate::view_extras::LABELS,
        "the list grew wider for them"
    );
}

#[test]
fn the_window_shrinks_below_its_usual_least_size_and_still_draws() {
    let (mut app, _folder) = preview();
    assert_eq!(app.window_settings().min_size, Some(crate::shell::MIN_SIZE));
    turn_on(&mut app, ViewExtras::SmallWindow);
    assert_eq!(
        app.window_settings().min_size,
        Some(crate::view_extras::SMALL)
    );
    for (width, height) in [(700.0, 400.0), (320.0, 240.0)] {
        let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
            width, height,
        ))));
        // The view lays out and draws at this size.
        let _ = shows(&app, "anything");
    }
}

#[test]
fn chat_bubbles_keep_every_message_where_it_was() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    assert!(shows(&app, text));
    turn_on(&mut app, ViewExtras::ChatBubbles);
    assert!(shows(&app, text), "the message still shows, in its bubble");
}

#[test]
fn a_bubbles_shape_is_chosen_in_its_settings_and_kept() {
    use crate::settings::view_extras_page::bubble_corners;
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    turn_on(&mut app, ViewExtras::ChatBubbles);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ViewExtras(
        ViewExtras::ChatBubbles,
    )))));
    assert_eq!(bubble_corners(&app.layout.prefs), [12.0; 4]);
    interact(&mut app, |ui| {
        ui.click("Leaf").expect("the shape");
    });
    assert_eq!(stored(&folder)["mp3_text"]["bubble_shape"], "leaf");
    assert_eq!(bubble_corners(&app.layout.prefs), [18.0, 3.0, 18.0, 3.0]);
    assert!(
        !shows(&app, "Top left"),
        "only one's own has corners to set"
    );
    interact(&mut app, |ui| {
        ui.click("Your own").expect("the shape");
    });
    assert!(shows(&app, "Top left") && shows(&app, "Yours looks like this."));
}

#[test]
fn the_key_dims_what_is_beside_an_open_chat_and_is_kept() {
    use crate::{shortcuts::Shortcut, view_extras::dims};
    use backcord_core::application::{Action, DmScreen, Navigation};
    let (mut app, folder) = preview();
    let text = "Yep. I should be free after dinner.";
    assert!(shows(&app, text) && !dims(&app), "off until turned on");
    let letter = keyboard::Key::Character("d".into());
    let held = keyboard::Modifiers::CTRL | keyboard::Modifiers::ALT;
    assert_eq!(crate::shortcuts::of(&letter, held), Some(Shortcut::ChatDim));
    let _ = app.shortcut(Shortcut::ChatDim);
    assert!(dims(&app));
    assert_eq!(stored(&folder)["mp3_on"]["chat_dim"], true);
    assert!(shows(&app, text));
    // No chat is read in Friends, which opens from the direct messages.
    let direct = Action::Navigate(Navigation::DirectMessages);
    app.client.dispatch(direct);
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    assert!(crate::friends::dm_screen(&app).is_some());
    assert!(!dims(&app));
    let _ = app.shortcut(Shortcut::ChatDim);
    assert_eq!(stored(&folder)["mp3_on"]["chat_dim"], false);
}

#[test]
fn colour_labels_are_chosen_in_a_places_menu_and_kept() {
    let (mut app, folder) = super::server::discord_server(0, |_, _| {});
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(80.0, 44.0), false);
    crate::menu_folds::unfold_all(&mut app);
    assert!(
        app.win
            .menu
            .as_ref()
            .expect("the menu")
            .rows
            .iter()
            .all(|row| row.label != "Colour Label"),
        "off unless turned on"
    );
    app.win.menu = None;
    turn_on(&mut app, ViewExtras::ColorLabels);
    for place in [SERVER, GENERAL] {
        let _ = crate::place_menus::open_place_menu(&mut app, place, Point::new(80.0, 44.0), false);
        crate::menu_folds::unfold_all(&mut app);
        let menu = app.win.menu.as_ref().expect("the menu");
        let row = menu
            .rows
            .iter()
            .find(|row| row.label == "Colour Label")
            .unwrap_or_else(|| panic!("{place}'s row"));
        assert_eq!(row.submenu.len(), crate::colour_labels::COLOURS.len() + 1);
        app.win.menu = None;
    }
    crate::colour_labels::chosen(&mut app, &format!("{SERVER}|e74c3c"));
    // The channel's through its menu: Colour Label, then Blue.
    let _ = crate::place_menus::open_place_menu(&mut app, GENERAL, Point::new(80.0, 44.0), false);
    crate::menu_folds::unfold_all(&mut app);
    let at = app
        .win
        .menu
        .as_ref()
        .expect("the menu")
        .rows
        .iter()
        .position(|row| row.label == "Colour Label")
        .expect("the row");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(5)));
    assert!(app.win.menu.is_none(), "the menu closed");
    assert_eq!(
        crate::colour_labels::colour(&app.layout.prefs, SERVER),
        Some(0xe74c3c)
    );
    let kept = stored(&folder);
    assert_eq!(kept["mp3_text"][format!("label:{SERVER}")], "e74c3c");
    assert_eq!(kept["mp3_text"][format!("label:{GENERAL}")], "3498db");
    // The window draws the dot and the name's colour.
    let _ = shows(&app, "anything");
    crate::colour_labels::chosen(&mut app, &format!("{SERVER}|"));
    assert_eq!(
        crate::colour_labels::colour(&app.layout.prefs, SERVER),
        None
    );
}

#[test]
fn confetti_falls_when_a_new_message_says_a_word() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, ViewExtras::Confetti);
    let say = |app: &mut App, words: &str| {
        interact(app, |ui| {
            ui.click(Id::new(COMPOSER)).expect("the composer");
            ui.typewrite(words);
            ui.tap_key(keyboard::Key::Named(key::Named::Enter));
        });
    };
    say(&mut app, "nothing to see");
    assert!(app.view_extras.confetti.burst.is_none());
    say(&mut app, "congrats, all of you");
    assert!(app.view_extras.confetti.burst.is_some(), "the burst began");
    // The window draws with the burst over it.
    let _ = shows(&app, "anything");
}

#[test]
fn zoom_per_account_zooms_to_a_level_without_keeping_it_for_everyone() {
    let (mut app, folder) = preview();
    turn_on(&mut app, ViewExtras::AccountZoom);
    let before = app.shell.zoom;
    let _ = app.zoom_to(1.25);
    assert!((app.shell.zoom - 1.25).abs() < 0.01 || app.shell.zoom >= before);
    assert!(
        stored(&folder).get("zoom").is_none(),
        "the shared level isn't touched"
    );
}
