//! Solo media and Solo testo in a chat's menu: off until their plug-in is
//! on, a time chosen runs one there, the header says so, the chat is kept
//! across a restart, and Stop forgets it. And Summon Henchmen's rows in a
//! message's menu.

use backcord_core::{
    auto_purge::PurgeMode,
    chat::{ChatMessage, Reaction},
};
use iced::{Point, Task};

use super::{server::discord_server, start};
use crate::{
    app::App,
    settings::{Event, Pref, purge_plugins::Setting},
};

const GENERAL: &str = "discord:10:11";

fn menu_rows(app: &mut App) -> Vec<crate::menus::MenuRow> {
    let _ = crate::place_menus::open_place_menu(app, GENERAL, Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(app);
    app.win
        .menu
        .take()
        .map(|menu| menu.rows)
        .unwrap_or_default()
}

fn turn_on(app: &mut App, mode: PurgeMode, on: bool) {
    let _ = app.settings_apply(Event::Pref(Pref::AutoPurge(Setting::On(mode, on))));
}

#[test]
fn a_chats_menu_runs_solo_media_on_schedule_and_keeps_it() {
    let (mut app, folder) = discord_server(0, |_, _| {});
    let labels = |rows: &[crate::menus::MenuRow]| -> Vec<String> {
        rows.iter().map(|row| row.label.to_string()).collect()
    };
    assert!(
        !labels(&menu_rows(&mut app)).contains(&"Media Only every…".to_owned()),
        "off until turned on"
    );
    turn_on(&mut app, PurgeMode::MediaOnly, true);
    let rows = menu_rows(&mut app);
    assert!(!labels(&rows).contains(&"Text Only every…".to_owned()));
    let media = rows
        .iter()
        .find(|row| row.label == "Media Only every…")
        .expect("offered once on");
    let times = labels(&media.submenu);
    assert_eq!(
        times,
        [
            "Every minute",
            "Every 5 minutes",
            "Every 15 minutes",
            "Every 30 minutes",
            "Every hour",
            "Every 6 hours",
            "Every day"
        ]
    );
    let fifteen = media.submenu[2].key.clone();
    let _ = crate::auto_purge::menu_act(&mut app, &fifteen, Task::none());
    let chat = app
        .client
        .state()
        .auto_purge
        .of(GENERAL)
        .expect("asked for")
        .clone();
    assert_eq!((chat.mode, chat.every_min), (PurgeMode::MediaOnly, 15));
    assert!(
        chat.next_ms > 0,
        "the first run went at once, the next is due later"
    );
    assert_eq!(
        app.layout.prefs.auto_purges.len(),
        1,
        "kept for the next start"
    );

    // Its menu ticks the time and offers Stop; the header says it runs.
    let rows = menu_rows(&mut app);
    let media = rows
        .iter()
        .find(|row| row.label == "Media Only every…")
        .unwrap();
    assert_eq!(media.submenu[2].check, crate::controls::Check::Current);
    assert!(labels(&rows).contains(&"Stop Media Only".to_owned()));
    app.client.app.state.selected = Some(GENERAL.into());
    assert_eq!(
        crate::auto_purge::header_label(app.ctx()).as_deref(),
        Some("Media Only · Every 15 minutes")
    );

    // A restart keeps it, and its plug-in on.
    drop(app);
    crate::layout::flush(folder.path());
    let mut app = start(&folder, false);
    let purges = &app.client.state().auto_purge;
    assert!(purges.media_only && !purges.text_only);
    let kept = purges.of(GENERAL).expect("kept");
    assert_eq!((kept.every_min, kept.running), (15, false));

    // Stop forgets it, and that's kept too.
    let _ = crate::auto_purge::menu_act(&mut app, &format!("stop:{GENERAL}"), Task::none());
    assert!(app.client.state().auto_purge.of(GENERAL).is_none());
    assert!(app.layout.prefs.auto_purges.is_empty());
}

/// The clock goes while a run is ahead, or while a chat is to be stopped;
/// not offline, nor as each run goes on.
#[test]
fn the_clock_goes_only_while_a_run_is_ahead() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let ticks = |app: &App| crate::auto_purge::subscription(app).is_some();
    assert!(!ticks(&app), "nothing asked for");
    turn_on(&mut app, PurgeMode::MediaOnly, true);
    let state = &mut app.client.app.state;
    state.discord_online = true;
    state.discord_user = Some("1".into());
    state.auto_purge.chats = vec![backcord_core::auto_purge::AutoPurgeChat {
        room: GENERAL.to_owned(),
        user: Some("1".into()),
        name: String::new(),
        mode: PurgeMode::MediaOnly,
        every_min: 5,
        newest: None,
        next_ms: backcord_core::clock::now_ms() + 60_000,
        running: false,
        deleted: 0,
    }];
    assert!(ticks(&app), "a run is ahead");
    app.client.app.state.auto_purge.chats[0].running = true;
    assert!(!ticks(&app), "its end starts the clock again");
    app.client.app.state.auto_purge.chats[0].running = false;
    app.client.app.state.discord_online = false;
    assert!(!ticks(&app), "offline nothing runs");
    // One protected since is stopped all the same.
    app.client.app.state.auto_purge.chats[0].room = "discord:@me:32".into();
    app.layout.prefs.send_trail_protect_dms = Some(true);
    assert!(ticks(&app));
}

/// A chat Backy protects after it was asked for runs no more, and is
/// forgotten; the others go on.
#[test]
fn a_chat_protected_since_stops_its_runs() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let asked = |room: &str| backcord_core::auto_purge::AutoPurgeChat {
        room: room.to_owned(),
        user: None,
        name: String::new(),
        mode: PurgeMode::MediaOnly,
        every_min: 5,
        newest: None,
        next_ms: 0,
        running: false,
        deleted: 0,
    };
    let rooms = |app: &App| -> Vec<String> {
        let chats = &app.client.state().auto_purge.chats;
        chats.iter().map(|chat| chat.room.clone()).collect()
    };
    app.client.app.state.auto_purge.chats = vec![asked(GENERAL), asked("discord:@me:31")];
    let _ = crate::auto_purge::tick(&mut app);
    assert_eq!(rooms(&app), [GENERAL, "discord:@me:31"], "not protected");
    // As soon as the setting changes.
    let _ = app.settings_apply(Event::Pref(Pref::Backy(crate::backy::Setting::ProtectDms(
        true,
    ))));
    assert_eq!(rooms(&app), [GENERAL]);
    // And on a tick, for one asked for otherwise.
    app.client.app.state.auto_purge.chats = vec![asked("discord:@me:32")];
    let _ = crate::auto_purge::tick(&mut app);
    assert!(rooms(&app).is_empty());
}

#[test]
fn a_custom_time_joins_the_menus_times() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    turn_on(&mut app, PurgeMode::TextOnly, true);
    let _ = app.settings_apply(Event::Pref(Pref::AutoPurge(Setting::Minutes(
        PurgeMode::TextOnly,
        "45".into(),
    ))));
    let rows = menu_rows(&mut app);
    let text = rows
        .iter()
        .find(|row| row.label == "Text Only every…")
        .expect("offered");
    assert_eq!(
        text.submenu
            .last()
            .map(|row| row.label.to_string())
            .as_deref(),
        Some("Every 45 minutes")
    );
}

#[test]
fn henchmen_rows_show_on_a_discord_message_with_reactions_while_on() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client.app.state.selected = Some(GENERAL.into());
    let mut message = ChatMessage {
        item: "d:5".into(),
        ..ChatMessage::default()
    };
    let labels = |app: &App, message: &ChatMessage| -> Vec<String> {
        crate::menus::hench_rows(app, message)
            .iter()
            .map(|row| row.label.to_string())
            .collect()
    };
    app.layout.prefs.summon_henchmen = Some(true);
    assert!(labels(&app, &message).is_empty(), "no reactions to copy");
    message.reactions.push(Reaction {
        key: "👍".into(),
        count: 2,
        ..Reaction::default()
    });
    assert_eq!(
        labels(&app, &message),
        [
            "Henchmen: react with all",
            "Henchmen: take the reactions back"
        ]
    );
    app.layout.prefs.summon_henchmen = Some(false);
    assert!(labels(&app, &message).is_empty(), "the plug-in is off");
}
