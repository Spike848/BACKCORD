//! Auto Theme Switcher's seasonal looks in the window: a season's theme
//! comes and goes with it, and its settings are kept.

use super::{
    interact, preview,
    settings::{open, stored},
    shows,
};
use crate::{
    app::{App, Message},
    seasons::{Motif, Part, SEASONS, keep, motif},
    settings::{Event, Extra, Section, Tweak},
};

fn index(key: &str) -> usize {
    let mut seasons = SEASONS.iter();
    seasons
        .position(|season| season.key == key)
        .expect("a season")
}

/// `key`'s season on all the year round, whatever today is.
fn all_year(app: &mut App, key: &str, on: bool) {
    let prefs = &mut app.layout.prefs;
    prefs.auto_theme = Some(true);
    let on = if on { "1" } else { "" };
    for (part, text) in [(Part::On, on), (Part::From, "01/01"), (Part::To, "31/12")] {
        keep(prefs, index(key), part, text.into());
    }
}

#[test]
fn a_seasons_theme_comes_with_it_and_the_one_before_goes_back() {
    let (mut app, folder) = preview();
    assert!(app.choose_theme("discord"));
    all_year(&mut app, "winter", true);
    let _ = app.sync();
    assert_eq!(app.theme.id, "discord", "it has no theme yet");
    let theme = |app: &mut App, id: &str| {
        keep(
            &mut app.layout.prefs,
            index("winter"),
            Part::Theme,
            id.into(),
        );
        let _ = app.sync();
    };
    theme(&mut app, "discord-light");
    assert_eq!(app.theme.id, "discord-light");
    assert_eq!(stored(&folder)["seasons"]["before"], "discord");
    // Another for the same season: the one before stays the same.
    theme(&mut app, "frost-blue");
    assert_eq!(app.theme.id, "frost-blue");
    assert_eq!(stored(&folder)["seasons"]["before"], "discord");
    all_year(&mut app, "winter", false);
    let _ = app.sync();
    assert_eq!(app.theme.id, "discord");
    assert!(stored(&folder)["seasons"].get("now").is_none());
    // One that's gone changes nothing.
    all_year(&mut app, "winter", true);
    theme(&mut app, "a theme deleted");
    assert_eq!(app.theme.id, "discord");
}

#[test]
fn a_theme_chosen_by_hand_in_a_season_stays() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("discord"));
    all_year(&mut app, "autumn", true);
    let autumn = index("autumn");
    keep(
        &mut app.layout.prefs,
        autumn,
        Part::Theme,
        "discord-light".into(),
    );
    let _ = app.sync();
    assert_eq!(app.theme.id, "discord-light");
    assert!(app.choose_theme("backdoor"));
    let _ = app.sync();
    assert_eq!(app.theme.id, "backdoor");
    all_year(&mut app, "autumn", false);
    let _ = app.sync();
    assert_eq!(app.theme.id, "backdoor", "after it too");
}

/// The day's and the night's themes wait while a season's shows, and are
/// what comes after it.
#[test]
fn the_days_and_the_nights_themes_wait_for_a_season() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("discord"));
    let prefs = &mut app.layout.prefs;
    prefs.day_theme = Some("backdoor".into());
    prefs.night_theme = Some("backdoor".into());
    all_year(&mut app, "summer", true);
    let summer = index("summer");
    keep(
        &mut app.layout.prefs,
        summer,
        Part::Theme,
        "discord-light".into(),
    );
    let _ = app.update(Message::AutoTheme);
    assert_eq!(app.theme.id, "discord-light");
    let _ = app.update(Message::AutoTheme);
    assert_eq!(app.theme.id, "discord-light");
    all_year(&mut app, "summer", false);
    let _ = app.update(Message::AutoTheme);
    assert_eq!(app.theme.id, "backdoor");
}

#[test]
fn it_snows_once_with_snowfall_and_winter_and_another_season_has_its_own() {
    let (mut app, _folder) = super::frame_guard::moving();
    let layers = |app: &App| crate::fun::overlays(app).len();
    assert_eq!(layers(&app), 0);
    all_year(&mut app, "winter", true);
    assert_eq!(motif(&app.layout.prefs), Some(Motif::Snow));
    assert_eq!(layers(&app), 1);
    app.layout.prefs.snowfall = Some(true);
    assert_eq!(layers(&app), 1);
    all_year(&mut app, "winter", false);
    all_year(&mut app, "spring", true);
    assert_eq!(layers(&app), 2, "snow and petals");
    app.layout.prefs.auto_theme = Some(false);
    assert_eq!(layers(&app), 1);
}

#[test]
fn the_switchers_dialog_has_the_seasons() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let dialog = Extra::Tweak(Tweak::AutoTheme);
    let _ = app.update(Message::Settings(Event::Extra(Some(dialog))));
    assert!(shows(&app, "SEASONAL LOOKS"));
    assert!(!shows(&app, "First day"), "all off");
    interact(&mut app, |ui| {
        ui.click("Halloween").expect("its switch");
    });
    assert_eq!(stored(&folder)["seasons"]["halloween"], "1");
    assert!(shows(&app, "First day") && shows(&app, "Last day"));
    let wrong = "Write each day as DD/MM, such as 25/12.";
    assert!(!shows(&app, wrong));
    keep(
        &mut app.layout.prefs,
        index("halloween"),
        Part::To,
        "31/02".into(),
    );
    assert!(shows(&app, wrong));
}
