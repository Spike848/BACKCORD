//! The notification plug-ins: off as they start, their cards and
//! dialogs, the boxes they add to people's and places' menus while on, and
//! the inbox's Keywords.

use backcord_core::{application::member_server, chat::KeywordHit};
use iced::Point;

use super::{interact, preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    controls::Check,
    settings::{Event, Extra, NotifySetting, Pref, Section},
    window_bar,
};

fn set(app: &mut App, setting: NotifySetting) {
    let _ = app.update(Message::Settings(Event::Pref(Pref::NotifyPlugin(setting))));
}

/// The open menu's rows: each one's label and tick.
fn rows(app: &App) -> Vec<(String, Check)> {
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| (row.label.to_string(), row.check))
        .collect()
}

fn tick(app: &App, label: &str) -> Option<Check> {
    rows(app)
        .into_iter()
        .find(|row| row.0 == label)
        .map(|row| row.1)
}

fn choose(app: &mut App, label: &str) {
    let at = rows(app)
        .iter()
        .position(|row| row.0 == label)
        .unwrap_or_else(|| panic!("no {label:?}"));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
}

/// Dave's menu in the member list, every section unfolded.
fn person_menu(app: &mut App) {
    let _ = crate::person_menu::open_person_menu(
        app,
        "4",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    crate::menu_folds::unfold_all(app);
}

fn place_menu(app: &mut App, place: &str) {
    let _ = crate::place_menus::open_place_menu(app, place, Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(app);
}

/// Each plug-in's card shows in Plugins, off as it starts; its dialog
/// shows its settings, and what's chosen is kept.
#[test]
fn notification_plugins_start_off_and_keep_their_settings() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    for name in [
        "One Ping per DM",
        "Bypass Do Not Disturb",
        "Quiet Hours",
        "Keyword Notify",
        "Message Notifier",
        "Silence Users",
        "Anti Ping",
    ] {
        let _ = app.update(Message::Settings(Event::PluginSearch(name.into())));
        assert!(shows(&app, name), "{name}");
    }
    let prefs = &app.layout.prefs;
    assert_eq!(
        [
            prefs.one_ping,
            prefs.bypass_dnd,
            prefs.quiet_hours,
            prefs.keyword_notify,
            prefs.message_notifier,
            prefs.silence_users,
            prefs.anti_ping,
        ],
        [None; 7],
        "off unless turned on"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::QuietHours))));
    for name in ["FROM", "TO", "Hide notifications too"] {
        assert!(shows(&app, name), "{name}");
    }
    assert!(!shows(&app, "Write each time as HH:MM, such as 23:00."));
    set(&mut app, NotifySetting::QuietFrom("25:00".into()));
    assert!(shows(&app, "Write each time as HH:MM, such as 23:00."));
    interact(&mut app, |ui| {
        ui.click("Hide notifications too").expect("the switch");
    });
    assert_eq!(app.layout.prefs.quiet_popups, Some(true));

    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::KeywordNotify))));
    for name in [
        "KEYWORDS",
        "REGULAR EXPRESSION",
        "Match case",
        "Ignore my messages",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    set(&mut app, NotifySetting::KeywordNotify(true));
    set(&mut app, NotifySetting::Keywords("deploy, release".into()));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::OnePing))));
    interact(&mut app, |ui| {
        ui.click("Only group DMs").expect("the choice");
    });
    let again = super::start(&folder, true);
    let prefs = &again.layout.prefs;
    assert_eq!(prefs.keyword_notify, Some(true));
    assert_eq!(prefs.keywords.as_deref(), Some("deploy, release"));
    assert_eq!(prefs.quiet_from.as_deref(), Some("25:00"));
    assert_eq!(prefs.one_ping_places, Some(2));
    crate::settings::notify_rules(&crate::layout::Prefs::default());
}

/// Someone's menu offers Notify When They Write, Silence Pings and Notify
/// in Do Not Disturb only while their plug-ins are on, ticked while
/// they're listed; the first two take each other's place.
#[test]
fn a_persons_menu_lists_them_for_the_plugins_on() {
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:12".into());
    let _ = app.sync();
    person_menu(&mut app);
    let labels = [
        "Notify When They Write",
        "Silence Pings",
        "Notify in Do Not Disturb",
    ];
    for label in labels {
        assert_eq!(tick(&app, label), None, "{label} while off");
    }
    let prefs = &mut app.layout.prefs;
    (
        prefs.message_notifier,
        prefs.silence_users,
        prefs.bypass_dnd,
    ) = (Some(true), Some(true), Some(true));
    person_menu(&mut app);
    let ticks = |app: &App| labels.map(|label| tick(app, label));
    assert_eq!(ticks(&app), [Some(Check::Box(false)); 3]);
    choose(&mut app, "Silence Pings");
    assert_eq!(app.layout.prefs.silenced_people.as_deref(), Some("4"));
    person_menu(&mut app);
    choose(&mut app, "Notify When They Write");
    assert_eq!(app.layout.prefs.notify_people.as_deref(), Some("4"));
    assert_eq!(app.layout.prefs.silenced_people.as_deref(), Some(""));
    person_menu(&mut app);
    choose(&mut app, "Notify in Do Not Disturb");
    assert_eq!(app.layout.prefs.bypass_dnd_users.as_deref(), Some("4"));
    person_menu(&mut app);
    assert_eq!(
        ticks(&app),
        [
            Some(Check::Box(true)),
            Some(Check::Box(false)),
            Some(Check::Box(true))
        ]
    );
    crate::settings::notify_rules(&crate::layout::Prefs::default());
}

/// Voice Alerts' people come from someone's menu while it's on, show by
/// name in its dialog, and tell together only once that's turned on.
#[test]
fn voice_alerts_people_come_from_the_menu_and_tell_together_by_choice() {
    use crate::settings::Tweak;
    let label = "Notify When in Voice";
    let together = "Only when they're all in voice";
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:12".into());
    let _ = app.sync();
    person_menu(&mut app);
    assert_eq!(tick(&app, label), None, "while off");
    app.layout.prefs.voice_alerts = Some(true);
    person_menu(&mut app);
    assert_eq!(tick(&app, label), Some(Check::Box(false)));
    choose(&mut app, label);
    assert_eq!(app.layout.prefs.voice_alert_people.as_deref(), Some("4"));
    app.win.menu = None;
    // The workspace shows, as while previewing: this server's state has no
    // account, and the window would be at the sign-in.
    app.client.app.state.preview = true;
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let dialog = Extra::Tweak(Tweak::VoiceAlerts);
    let _ = app.update(Message::Settings(Event::Extra(Some(dialog))));
    assert!(shows(&app, together));
    assert!(!shows(&app, "Anywhere in voice"), "each time, as ever");
    interact(&mut app, |ui| {
        ui.click(together).expect("the switch");
    });
    assert_eq!(app.layout.prefs.voice_alerts_together, Some(true));
    assert_eq!(app.layout.prefs.voice_alerts_anywhere, None, "one channel");
    interact(&mut app, |ui| {
        ui.click("Anywhere in voice").expect("the choice");
    });
    assert_eq!(app.layout.prefs.voice_alerts_anywhere, Some(true));
    interact(&mut app, |ui| {
        ui.click("Remove").expect("their button");
    });
    assert_eq!(app.layout.prefs.voice_alert_people.as_deref(), Some(""));
    backcord_core::watch_alerts::set_voice_alerts(None);
}

/// Bypass Do Not Disturb adds its box to a server's and a channel's menus
/// while it's on, listing them by their Discord ids.
#[test]
fn places_menus_offer_bypass_while_it_is_on() {
    const SERVER: &str = "discord:10";
    const GENERAL: &str = "discord:10:11";
    let (mut app, _folder) = discord_server(0, |_, _| {});
    place_menu(&mut app, GENERAL);
    assert_eq!(tick(&app, "Notify in Do Not Disturb"), None, "off");
    app.layout.prefs.bypass_dnd = Some(true);
    place_menu(&mut app, GENERAL);
    assert_eq!(
        tick(&app, "Notify in Do Not Disturb"),
        Some(Check::Box(false))
    );
    choose(&mut app, "Notify in Do Not Disturb");
    assert_eq!(app.layout.prefs.bypass_dnd_channels.as_deref(), Some("11"));
    place_menu(&mut app, GENERAL);
    assert_eq!(
        tick(&app, "Notify in Do Not Disturb"),
        Some(Check::Box(true))
    );
    place_menu(&mut app, SERVER);
    choose(&mut app, "Notify in Do Not Disturb");
    assert_eq!(app.layout.prefs.bypass_dnd_servers.as_deref(), Some("10"));
    // Ticked again, it takes the channel off.
    place_menu(&mut app, GENERAL);
    choose(&mut app, "Notify in Do Not Disturb");
    assert_eq!(app.layout.prefs.bypass_dnd_channels.as_deref(), Some(""));
    crate::settings::notify_rules(&crate::layout::Prefs::default());
}

/// The inbox's Keywords shows while Keyword Notify is on, lists its
/// messages, and Clear empties it.
#[test]
fn the_inbox_lists_keywords_while_keyword_notify_is_on() {
    let (mut app, _folder) = preview();
    app.shell.own_title_bar = true;
    crate::window_bar::fit_window(&mut app);
    app.client.app.state.keyword_hits = vec![KeywordHit {
        room: "discord:10:11".into(),
        item: "d:5".into(),
        title: "Sam in #general (Test)".into(),
        body: "deploy at five".into(),
        avatar: None,
        at: 1_700_000_000_000,
    }];
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(!shows(&app, "Keywords"), "Keyword Notify is off");
    app.layout.prefs.keyword_notify = Some(true);
    let _ = app.sync();
    assert!(shows(&app, "Keywords"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Keywords,
    )));
    assert!(shows(&app, "Sam in #general (Test)"));
    assert!(shows(&app, "deploy at five"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxClearKeywords));
    assert!(app.client.state().keyword_hits.is_empty());
    assert!(shows(
        &app,
        "When a message says one of Keyword Notify's keywords, it shows up here."
    ));
}
