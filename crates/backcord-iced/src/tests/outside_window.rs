//! The ways to run BACKCORD beside its window: `settings/pages/outside_window_page.rs`
//! and `outside_window.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        outside_window_page::{self, OutsideWindow, Setting},
    },
};
use backcord_core::outside_window_prefs;

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::OutsideWindow(setting)));
}

/// Each is a card of Plugins in Tools, off as it starts; its switch is
/// kept where the command line and headless mode read it, and its gear
/// opens its dialog.
#[test]
fn they_start_off_and_their_switches_reach_the_command_line() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in OutsideWindow::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!outside_window_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::OutsideWindow(Setting::On(plugin, true))),
            Some(PluginGroup::Tools)
        );
        crate::layout::flush(folder.path());
        assert!(!outside_window_prefs::read(folder.path()).is_on(plugin.key()));
        set(&mut app, Setting::On(plugin, true));
        assert!(outside_window_page::is_on(&app.layout.prefs, plugin));
        crate::layout::flush(folder.path());
        assert!(
            outside_window_prefs::read(folder.path()).is_on(plugin.key()),
            "{plugin:?} as backcord cli reads it"
        );
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::OutsideWindow(
            plugin,
        )))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        outside_window_page::is_on(&kept.prefs, OutsideWindow::IrcBridge),
        "after a restart"
    );
}

/// A new password gives the same account a new login: IRC Bridge and Folder
/// Mirror, which read it once, start again with it.
#[test]
fn a_new_login_of_the_same_account_starts_them_again() {
    let before = crate::outside_window::signed_in_as("1".into());
    backcord_core::backcord_discord::token::login_changed();
    assert_ne!(crate::outside_window::signed_in_as("1".into()), before);
}

/// IRC Bridge's settings are kept where headless mode reads them, and
/// its dialog says which rules it can't read.
#[test]
fn the_bridge_keeps_its_settings_and_tells_of_bad_rules() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(OutsideWindow::IrcBridge, true));
    // It listens only with a password: turning it on makes one, kept after.
    let made = outside_window_page::text_of(&app.layout.prefs, outside_window_prefs::IRC_PASSWORD)
        .to_owned();
    assert_eq!(made.len(), 32);
    set(&mut app, Setting::On(OutsideWindow::IrcBridge, true));
    assert_eq!(
        outside_window_page::text_of(&app.layout.prefs, outside_window_prefs::IRC_PASSWORD),
        made
    );
    set(
        &mut app,
        Setting::Text(outside_window_prefs::IRC_PORT, "6670".into()),
    );
    set(
        &mut app,
        Setting::Text(
            outside_window_prefs::IRC_RULES,
            "drop: ^! ;; drop: (".into(),
        ),
    );
    crate::layout::flush(folder.path());
    let read = outside_window_prefs::read(folder.path());
    assert_eq!(read.text(outside_window_prefs::IRC_PORT), "6670");
    assert_eq!(
        read.text(outside_window_prefs::IRC_RULES),
        "drop: ^! ;; drop: ("
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::OutsideWindow(
        OutsideWindow::IrcBridge,
    )))));
    let errors = backcord_core::irc_bridge::parse_rules("drop: ^! ;; drop: (").1;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("rule 2:"));
    assert!(shows(&app, &errors[0]), "the bad rule is named");
    // The preview never starts a bridge or a mirror.
    assert!(!crate::outside_window::may_run_here(&app));
}
