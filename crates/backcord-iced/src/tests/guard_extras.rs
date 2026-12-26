//! The plug-ins of `settings/pages/guard_extras_page.rs`, the keybinds that
//! show the window and switch accounts, and Animate's pointed choice.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    settings::{
        Event, Extra, Pref, Section,
        guard_extras_page::{self, GuardExtras, Setting},
    },
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn set(app: &mut App, pref: Pref) {
    let _ = app.settings_apply(Event::Pref(pref));
}

/// Each has its card in Plugins, off, in a section; its switch is kept in
/// layout.json and read back after a restart.
#[test]
fn each_has_a_card_off_at_first_whose_switch_is_kept() {
    let (mut app, folder) = preview();
    let switches = crate::settings::plugin_switches(app.ctx());
    for plugin in GuardExtras::ALL {
        let card = switches
            .iter()
            .find(|switch| switch.name == plugin.name())
            .unwrap_or_else(|| panic!("{plugin:?} has a card"));
        assert_eq!(
            card.on,
            matches!(
                plugin,
                GuardExtras::MentionShield | GuardExtras::Backread | GuardExtras::Lookalike
            ),
            "{plugin:?} starts off, but those on until turned off"
        );
        assert!(crate::settings::PluginGroup::of(&card.flip).is_some());
    }
    // Those that change nothing outside this window, which the tests
    // running beside this one would see.
    let local = [
        GuardExtras::Lookalike,
        GuardExtras::PrivateInfo,
        GuardExtras::MentionShield,
    ];
    for plugin in local {
        set(&mut app, Pref::GuardExtras(Setting::On(plugin, true)));
        assert!(guard_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mp5_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(guard_extras_page::is_on(
        &kept.prefs,
        GuardExtras::MentionShield
    ));
    assert!(!guard_extras_page::is_on(
        &kept.prefs,
        GuardExtras::GiftRedeem
    ));
    assert!(crate::name_tags::Shown::of(&app.layout.prefs).lookalikes);
    assert!(crate::hide_personal::on(&app.layout.prefs));
    set(
        &mut app,
        Pref::GuardExtras(Setting::On(GuardExtras::MentionShield, false)),
    );
    assert_eq!(stored(&folder)["mp5_on"]["mention_shield"], false);
}

/// The gears open each one's settings, which are kept as typed.
#[test]
fn their_settings_show_behind_the_gear_and_are_kept() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::GuardExtras(
        GuardExtras::MentionShield,
    )))));
    assert!(shows(&app, "PEOPLE MENTIONED"));
    assert!(shows(&app, "Also cover @everyone and @here"));
    set(
        &mut app,
        Pref::GuardExtras(Setting::Text(
            guard_extras_page::SHIELD_COUNT.into(),
            "8".into(),
        )),
    );
    assert_eq!(stored(&folder)["mp5_text"]["mention_shield_count"], "8");
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::GuardExtras(
        GuardExtras::Backread,
    )))));
    assert!(shows(&app, "MESSAGES AT A TIME"));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::GuardExtras(
        GuardExtras::GiftRedeem,
    )))));
    assert!(shows(&app, "WEBHOOK"));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::GuardExtras(
        GuardExtras::Invidious,
    )))));
    assert!(shows(&app, "INSTANCE"));
    assert!(shows(&app, "No instance chosen yet."));
}

/// Messages offers the fourth Animate choice, kept as "pointed", with
/// which nothing plays but under the pointer.
#[test]
fn animate_offers_only_the_message_under_the_pointer() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Only the message under the pointer"));
    set(&mut app, Pref::Animate(3));
    assert_eq!(app.layout.prefs.animate, crate::layout::Animate::Pointed);
    assert_eq!(stored(&folder)["animate"], "pointed");
    app.shell.focused = true;
    assert!(!crate::pictures::plays(&app), "nothing plays by itself");
}

/// Show BACKCORD and the account keybinds are offered and do no harm with
/// the window in front and one account.
#[test]
fn the_window_and_account_keybinds_are_offered() {
    use backcord_core::keybinds::Action;
    let (mut app, _folder) = preview();
    for action in [
        Action::ShowWindow,
        Action::NextAccount,
        Action::PreviousAccount,
        Action::NavigateToCall,
    ] {
        assert!(Action::OFFERED.contains(&action));
        assert!(!action.holds());
        let count = app.keybinds.count;
        let _ = app.update(Message::Keybinds(
            count,
            crate::keybinds::Told::Toggled(action),
        ));
    }
    assert!(!app.client.state().busy, "no switch with one account");
}
