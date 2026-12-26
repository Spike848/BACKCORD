//! Help, in Settings: a question answered with what does it, what it is and
//! a button that goes there; what someone coming from Discord finds; and
//! that all it points at is there.

use backcord_iced_kit::i18n;
use iced_test::selector::Candidate;

use super::{change, interact, present, preview, settings::open, settings_search::gather, shows};
use crate::{
    app::{App, Message},
    settings::{Event, Section, Settings},
    switcher::Event as SwitcherEvent,
};

fn ask(app: &mut App, words: &str) {
    let _ = app.update(Message::Settings(Event::Ask(words.into())));
}

fn section(app: &App) -> Option<Section> {
    app.win.settings.get().map(Settings::section)
}

/// Every setting the page points at is on the page it names, every shortcut
/// among Keyboard Combos', and all have their Italian.
#[test]
fn all_it_points_at_is_there() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    let (settings, shortcuts) = crate::settings::help_places();
    for (page, label) in settings {
        assert!(i18n::known(label), "{label}");
        // Its settings come with the account's data.
        if page == Section::Privacy {
            continue;
        }
        let laid = crate::settings::laid_out(page, Default::default(), app.ctx());
        assert!(laid.iter().any(|one| one == label), "{label} on {page:?}");
    }
    let found = crate::shortcuts::combos_named(shortcuts);
    assert_eq!(found.len(), shortcuts.len(), "{found:?}");
    assert!(
        crate::settings::plugin_switches(app.ctx())
            .iter()
            .any(|card| card.name == "Import from Other Mods")
    );
}

#[test]
fn it_says_what_comes_along_and_what_to_set_again() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Help);
    for words in [
        "COMING FROM DISCORD",
        "What you muted, and each server's and channel's notifications",
        "WHAT TO SET AGAIN HERE",
        "Add a Keybind",
        "WHERE THINGS ARE",
        "Toggle Command Palette",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

/// A question brings the setting with what its page says of it, and the
/// plug-in with what its card does; Enter goes to the first.
#[test]
fn a_question_is_answered_and_leads_there() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Help);
    ask(&mut app, "zzqx");
    assert!(shows(&app, "Searching…"), "its pages are still to come");
    gather(&mut app);
    assert!(shows(
        &app,
        "Nothing found. Try a single word, such as noise, theme or overlay."
    ));
    assert!(!present(&app, "COMING FROM DISCORD"));

    ask(&mut app, "send queue");
    assert!(shows(&app, "Send Queue"));
    let card = crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .find(|card| card.name == "Send Queue")
        .expect("its card");
    assert!(shows(&app, &card.about), "what it does");
    let _ = app.update(Message::Settings(Event::AskFirst));
    assert_eq!(section(&app), Some(card.home.unwrap_or(Section::Extras)));

    // A setting, with the line under its switch.
    let _ = app.update(Message::Settings(Event::Open(Section::Help)));
    ask(&mut app, "search on this pc");
    assert!(shows(&app, "Search on This PC"));
    assert!(shows(&app, "In Settings, Chat, under this name."));

    // Nothing asked: the page as it opened.
    ask(&mut app, " ");
    assert!(shows(&app, "COMING FROM DISCORD"));
    let _ = app.update(Message::Settings(Event::AskFirst));
    assert_eq!(section(&app), Some(Section::Help), "nowhere to go");
}

/// The keys that do what's asked show with it.
#[test]
fn a_question_finds_the_keys_too() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Help);
    gather(&mut app);
    ask(&mut app, "how to upload a file");
    assert!(shows(&app, "Upload a file"));
    assert!(shows(&app, "Keyboard shortcuts"));
}

#[test]
fn a_click_on_open_goes_there() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Help);
    gather(&mut app);
    ask(&mut app, "keybinds");
    interact(&mut app, |ui| {
        let title = ui.find("A page of Settings.").expect("the page's answer");
        let row = title.visible_bounds().expect("in view");
        // The button beside it, not one of the window behind.
        let button = ui
            .find(|candidate: Candidate<'_>| match candidate {
                Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } if content == "Open"
                    && bounds.x > row.x
                    && (bounds.center_y() - row.center_y()).abs() < 40.0 =>
                {
                    Some(bounds)
                }
                _ => None,
            })
            .expect("its button");
        ui.point_at(button.center());
        ui.simulate(iced_test::simulator::click());
    });
    assert_eq!(section(&app), Some(Section::Keybinds));
}

/// The command palette lists it with Settings' other pages.
#[test]
fn the_command_palette_opens_it() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(">help".into())));
    assert_eq!(app.quick.places[0].name, "Help");
    let _ = app.update(Message::Switcher(SwitcherEvent::Go));
    assert_eq!(section(&app), Some(Section::Help));
}
