//! The plug-ins of `settings/pages/alert_extras_page.rs` and `alert_extras.rs`.

use backcord_core::{
    alert_history,
    chat::{Alert, OwnNotice},
};
use iced::{Point, window};

use super::{change, interact, preview, server::discord_server, shows, unread};
use crate::{
    alert_extras::{Event as AlertEvent, WAITING, break_ends, end_all},
    app::{App, Message},
    controls::Check,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        alert_extras_page::{self, AlertExtras, Setting},
    },
    window_bar::{self, Tab},
};

const WORDS: &str = "Shall we meet at the pier?";

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::AlertExtras(setting)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Has the window open and in front, with another conversation than those
/// told of, so what's told shows as a card in it.
fn in_front(app: &mut App) {
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(app, |state| state.selected = Some("games".into()));
    app.shell.notices.clear();
}

/// A message's notification, raised as the core raises one.
fn told(app: &mut App, room: &str) {
    raise(app, message(room));
}

fn raise(app: &mut App, alert: Alert) {
    app.client.notify(alert);
    let _ = app.shell_sync();
}

fn message(room: &str) -> Alert {
    Alert {
        room: room.into(),
        title: "Riley".into(),
        body: WORDS.into(),
        picture: None,
        call: false,
        mention: false,
        relationship: false,
        friend: None,
        event: false,
        notice: None,
        english_body: false,
    }
}

fn read_all(app: &mut App) {
    change(app, |state| {
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
}

/// Each is a card of Plugins in Notifications' section, off as it starts,
/// with a dialog, and its switch is kept.
#[test]
fn they_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    for (plugin, option) in [
        (AlertExtras::BreakTimer, "TAKE A BREAK"),
        (AlertExtras::BundleAlerts, "Mentions come at once"),
        (AlertExtras::AlertHistory, "KEEP FOR"),
    ] {
        assert!(!alert_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::AlertExtras(Setting::On(plugin, true))),
            Some(PluginGroup::Notifications)
        );
        set(&mut app, Setting::On(plugin, true));
        assert_eq!(stored(&folder)["ma1_on"][plugin.key()], true);
        let open = Event::Extra(Some(Extra::AlertExtras(plugin)));
        let _ = app.update(Message::Settings(open));
        assert!(shows(&app, option), "{plugin:?}");
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(alert_extras_page::is_on(
        &kept.prefs,
        AlertExtras::BreakTimer
    ));
}

/// A break holds the messages, lets a reminder through, and tells once at
/// its end; Focus Mode stays as it was.
#[test]
fn a_break_holds_messages_and_tells_of_them_once() {
    let (mut app, folder) = preview();
    in_front(&mut app);
    let _ = app.update(Message::AlertExtras(AlertEvent::Break(25)));
    assert_eq!(break_ends(&app.layout.prefs), None, "off");
    set(&mut app, Setting::On(AlertExtras::BreakTimer, true));
    let _ = app.update(Message::AlertExtras(AlertEvent::Break(50)));
    assert!(break_ends(&app.layout.prefs).is_some());
    assert!(!app.layout.prefs.focus_mode);
    let kept = stored(&folder);
    assert_eq!(kept["ma1_text"]["break_minutes"], "50");
    assert!(
        kept["ma1_text"].get("~break_ends").is_none(),
        "for the moment only"
    );

    unread(&mut app, "riley", 0);
    told(&mut app, "riley");
    told(&mut app, "riley");
    assert!(app.shell.notices.rooms().is_empty());
    raise(
        &mut app,
        Alert {
            notice: Some(OwnNotice::Reminder),
            ..message("riley")
        },
    );
    assert_eq!(app.shell.notices.rooms(), ["riley"], "a reminder");
    app.shell.notices.clear();

    // Its timer, too early, does nothing.
    let _ = app.update(Message::AlertExtras(AlertEvent::Due(1)));
    assert!(break_ends(&app.layout.prefs).is_some());
    let _ = end_all(&mut app);
    assert_eq!(app.shell.notices.rooms(), ["riley"], "the one chat waiting");
    assert_eq!(break_ends(&app.layout.prefs), None);
    app.shell.notices.clear();
    told(&mut app, "riley");
    assert_eq!(app.shell.notices.rooms(), ["riley"], "as before it");
}

/// What was read in a break isn't told of; more than one chat opens the
/// inbox.
#[test]
fn a_breaks_end_counts_what_is_still_unread() {
    let (mut app, _folder) = preview();
    in_front(&mut app);
    set(&mut app, Setting::On(AlertExtras::BreakTimer, true));
    let _ = app.update(Message::AlertExtras(AlertEvent::Break(15)));
    told(&mut app, "riley");
    read_all(&mut app);
    let _ = app.update(Message::AlertExtras(AlertEvent::EndBreak));
    assert!(app.shell.notices.rooms().is_empty(), "all read");

    let _ = app.update(Message::AlertExtras(AlertEvent::Break(15)));
    unread(&mut app, "riley", 0);
    told(&mut app, "riley");
    told(&mut app, "discord:10:99");
    // Turned off, it ends too.
    set(&mut app, Setting::On(AlertExtras::BreakTimer, false));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), [WAITING]);
    let opened = crate::desktop::Heard::Opened(WAITING.into());
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(opened)));
    assert_eq!(
        app.inbox.as_ref().map(|inbox| inbox.tab),
        Some(Tab::Unreads)
    );
}

/// The account's menu has its row while it's on: the breaks to take, then
/// the end of the one going.
#[test]
fn the_accounts_menu_starts_and_ends_a_break() {
    let (mut app, _folder) = preview();
    app.shell.frame.height = 1600.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Status(crate::status::Event::Toggle));
    assert!(!shows(&app, "Break Timer"));
    set(&mut app, Setting::On(AlertExtras::BreakTimer, true));
    interact(&mut app, |ui| {
        ui.click("Break Timer").expect("its row");
    });
    interact(&mut app, |ui| {
        ui.click("15 minutes").expect("a break");
    });
    let ends = break_ends(&app.layout.prefs).expect("it goes");
    assert!(shows(&app, &ends));
    interact(&mut app, |ui| {
        ui.click("End the Break").expect("its end");
    });
    assert_eq!(break_ends(&app.layout.prefs), None);
}

/// A chosen server's messages wait to be told of together; its mentions,
/// and what's of elsewhere, come at once.
#[test]
fn a_servers_messages_come_in_one_notification() {
    const GENERAL: &str = "discord:10:11";
    let (mut app, _folder) = discord_server(0, |_, _| {});
    in_front(&mut app);
    set(&mut app, Setting::On(AlertExtras::BundleAlerts, true));
    told(&mut app, GENERAL);
    assert_eq!(app.shell.notices.rooms(), [GENERAL], "not chosen");
    app.shell.notices.clear();

    let servers = Setting::Text(alert_extras_page::BUNDLE_SERVERS, "10".into());
    set(&mut app, servers);
    unread(&mut app, GENERAL, 1);
    told(&mut app, GENERAL);
    told(&mut app, GENERAL);
    assert!(app.shell.notices.rooms().is_empty());
    let mention = || Alert {
        mention: true,
        ..message(GENERAL)
    };
    raise(&mut app, mention());
    assert_eq!(app.shell.notices.rooms(), [GENERAL], "a mention");
    app.shell.notices.clear();
    told(&mut app, "discord:20:21");
    assert_eq!(app.shell.notices.rooms(), ["discord:20:21"], "another's");
    app.shell.notices.clear();
    let _ = end_all(&mut app);
    assert_eq!(app.shell.notices.rooms(), [GENERAL], "together");
    app.shell.notices.clear();
    let _ = end_all(&mut app);
    assert!(app.shell.notices.rooms().is_empty(), "once");

    let wait = Setting::Text(alert_extras_page::BUNDLE_MENTIONS, "off".into());
    set(&mut app, wait);
    raise(&mut app, mention());
    assert!(app.shell.notices.rooms().is_empty(), "mentions wait too");
    set(&mut app, Setting::On(AlertExtras::BundleAlerts, false));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), [GENERAL], "turned off");
}

/// What Bypass Do Not Disturb lets through is told at once, and a sum-up due
/// in Do Not Disturb or Focus Mode is told once they end, as a mention where
/// one was held.
#[test]
fn what_is_over_waits_for_quiet_to_end() {
    let (mut app, _folder) = preview();
    in_front(&mut app);
    set(&mut app, Setting::On(AlertExtras::BreakTimer, true));
    let _ = app.update(Message::AlertExtras(AlertEvent::Break(15)));
    unread(&mut app, "riley", 1);
    raise(
        &mut app,
        Alert {
            mention: true,
            ..message("riley")
        },
    );
    change(&mut app, |state| {
        state.discord_presence = Some("dnd".into());
    });
    told(&mut app, "discord:10:98");
    assert_eq!(app.shell.notices.rooms(), ["discord:10:98"], "let through");
    app.shell.notices.clear();
    let _ = end_all(&mut app);
    assert!(app.shell.notices.rooms().is_empty(), "Do Not Disturb");
    assert_eq!(break_ends(&app.layout.prefs), None, "it's over");
    app.layout.prefs.focus_mode = true;
    change(&mut app, |state| state.discord_presence = None);
    let _ = app.shell_sync();
    assert!(app.shell.notices.rooms().is_empty(), "Focus Mode");
    app.layout.prefs.focus_mode = false;
    let sum_up = crate::alert_extras::waiting(&app);
    assert_eq!(sum_up.map(|alert| alert.mention), Some(true));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["riley"]);
    app.shell.notices.clear();
    let _ = app.shell_sync();
    assert!(app.shell.notices.rooms().is_empty(), "once");
}

/// A bundle that's over in a break is told of at the break's end, and
/// Message Notifier's people aren't bundled.
#[test]
fn a_bundle_joins_the_break_and_leaves_out_the_people_watched() {
    const CHAT: &str = "discord:10:97";
    let (mut app, _folder) = discord_server(0, |_, _| {});
    in_front(&mut app);
    set(&mut app, Setting::On(AlertExtras::BundleAlerts, true));
    let servers = Setting::Text(alert_extras_page::BUNDLE_SERVERS, "10".into());
    set(&mut app, servers);
    told(&mut app, CHAT);
    set(&mut app, Setting::On(AlertExtras::BreakTimer, true));
    let _ = app.update(Message::AlertExtras(AlertEvent::Break(15)));
    set(&mut app, Setting::On(AlertExtras::BundleAlerts, false));
    let _ = app.shell_sync();
    assert!(app.shell.notices.rooms().is_empty(), "in the break");
    let _ = end_all(&mut app);
    assert_eq!(app.shell.notices.rooms(), [CHAT], "at its end");
    app.shell.notices.clear();

    set(&mut app, Setting::On(AlertExtras::BundleAlerts, true));
    backcord_core::last_notified::note(CHAT, "42");
    app.layout.prefs.notify_people = Some("42".into());
    told(&mut app, CHAT);
    assert!(
        app.shell.notices.rooms().is_empty(),
        "Message Notifier is off"
    );
    app.layout.prefs.message_notifier = Some(true);
    told(&mut app, CHAT);
    assert_eq!(app.shell.notices.rooms(), [CHAT]);
}

/// A server's menu has the box while the plug-in is on.
#[test]
fn a_servers_menu_chooses_it() {
    const SERVER: &str = "discord:10";
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let row = |app: &mut App| {
        let _ = crate::place_menus::open_place_menu(app, SERVER, Point::new(100.0, 100.0), false);
        crate::menu_folds::unfold_all(app);
        let rows = &app.win.menu.as_ref().expect("a menu").rows;
        let at = rows.iter().position(|row| row.label == "Bundle Alerts")?;
        Some((at, rows[at].check))
    };
    assert_eq!(row(&mut app), None, "off");
    set(&mut app, Setting::On(AlertExtras::BundleAlerts, true));
    for (before, after) in [(false, "10"), (true, "")] {
        let (at, check) = row(&mut app).expect("its row");
        assert_eq!(check, Check::Box(before));
        let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
        let prefs = &app.layout.prefs;
        let kept = alert_extras_page::text_of(prefs, alert_extras_page::BUNDLE_SERVERS);
        assert_eq!(kept, after);
    }
}

/// The inbox's History lists what was told and what was kept quiet; a
/// message deleted leaves its text, and Clear empties it.
#[test]
fn the_inbox_lists_the_notifications_while_the_history_is_on() {
    let (mut app, _folder) = preview();
    app.shell.own_title_bar = true;
    crate::window_bar::fit_window(&mut app);
    in_front(&mut app);
    told(&mut app, "riley");
    assert_eq!(alert_history::newest(9).1, 0, "off");
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(!shows(&app, "History"));
    set(&mut app, Setting::On(AlertExtras::AlertHistory, true));
    let _ = app.sync();
    assert!(shows(&app, "History"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(Tab::History)));
    let empty = "The notifications you get from now on are listed here.";
    assert!(shows(&app, empty));

    alert_history::note("riley", WORDS, "77");
    told(&mut app, "riley");
    app.shell.notices.clear();
    let _ = app.sync();
    assert!(shows(&app, WORDS));
    assert!(!shows(&app, "Kept quiet"));
    let (entries, _) = alert_history::newest(9);
    assert_eq!(entries[0].item.as_deref(), Some("d:77"));

    app.lock.locked = true;
    assert!(crate::alert_extras::history(&app).is_none(), "App Lock");
    app.lock.locked = false;

    alert_history::forget("77");
    let _ = app.sync();
    assert!(!shows(&app, WORDS));
    assert!(shows(&app, "Message deleted"));

    app.layout.prefs.focus_mode = true;
    told(&mut app, "riley");
    let _ = app.sync();
    assert!(shows(&app, "Kept quiet"), "Focus Mode held it");
    assert_eq!(alert_history::newest(9).1, 2);

    let _ = app.update(Message::Bar(window_bar::Event::InboxClearHistory));
    assert!(shows(&app, empty));
    // Turned off with its tab open, the inbox goes back to its first.
    set(&mut app, Setting::On(AlertExtras::AlertHistory, false));
    let _ = app.sync();
    assert_eq!(
        app.inbox.as_ref().map(|inbox| inbox.tab),
        Some(Tab::Unreads)
    );
}

/// While locked nobody starts a break or empties the history, and the
/// timers go on.
#[test]
fn app_lock_refuses_what_a_person_asks() {
    let refused = |event| crate::app_lock::refuses(&Message::AlertExtras(event));
    assert!(refused(AlertEvent::Break(15)));
    assert!(refused(AlertEvent::EndBreak));
    assert!(refused(AlertEvent::ClearHistory));
    assert!(refused(AlertEvent::MoreHistory));
    assert!(!refused(AlertEvent::Due(1)));
    assert!(!refused(AlertEvent::HistoryRead));
}
