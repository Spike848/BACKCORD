//! Backy Scanner: its page under PLUGINS, in order; Send Trail's history
//! searched and filtered; Purge selected keeping what Settings protect and
//! handing the rest to the core's deletion, its card counting and
//! cancelling; and Backy activity's clock by the Inbox with its popout.

use backcord_core::{
    application::SentPurge,
    chat::{Command, DiscordCommand, Event as CoreEvent},
    send_trail::Record,
};

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    backy::{Event, Popout, Setting},
    settings::{Event as SettingsEvent, Pref, Section},
    window_bar,
};

const DAY: u64 = 24 * 60 * 60 * 1000;

/// Settings on Backy Scanner, in a window tall enough for its page.
fn open(app: &mut App) {
    app.shell.frame.height = 2400.0;
    window_bar::fit_window(app);
    let _ = app.update(Message::Settings(SettingsEvent::Open(
        Section::BackyScanner,
    )));
}

/// A message sent `ago` milliseconds back: in a server's #general, or in
/// the DM `21` with `31`.
fn sent(id: &str, ago: u64, dm: bool) -> Record {
    Record {
        id: id.into(),
        channel: if dm { "21".into() } else { "11".into() },
        guild: (!dm).then(|| "10".into()),
        at: backcord_core::clock::now_ms() - ago,
        content: format!("note {id}"),
        preview: format!("note {id}"),
        place: if dm { "Sam".into() } else { "#general".into() },
        server: (!dm).then(|| "Fake Server".into()),
        recipients: if dm { vec!["31".into()] } else { vec![] },
        ..Default::default()
    }
}

/// The history shows `records`, the newest first.
fn pin(app: &mut App, records: Vec<Record>) {
    app.win
        .settings
        .get_mut()
        .expect("Settings open")
        .backy
        .pin(records);
}

fn backy(app: &mut App, event: Event) {
    let _ = app.update(Message::Settings(SettingsEvent::Backy(event)));
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.update(Message::Settings(SettingsEvent::Pref(Pref::Backy(setting))));
}

/// The ids the history shows, the newest first.
fn found(app: &App) -> Vec<String> {
    app.win
        .settings
        .get()
        .expect("Settings open")
        .backy
        .found()
        .iter()
        .map(|record| record.id.clone())
        .collect()
}

/// What the last Purge selected handed the core, by message id.
fn purged(app: &App) -> Option<Vec<String>> {
    app.client
        .sent
        .iter()
        .rev()
        .find_map(|command| match command {
            Command::Discord(DiscordCommand::PurgeSent { messages }) => {
                Some(messages.iter().map(|(_, id)| id.clone()).collect())
            }
            _ => None,
        })
}

#[test]
fn backy_scanner_is_listed_under_plugins_and_opens_in_order() {
    let (mut app, _folder) = preview();
    let pages: Vec<Section> = crate::settings::pages().map(|page| page.0).collect();
    let tools = pages
        .iter()
        .position(|page| *page == Section::Tools)
        .expect("Tools");
    assert_eq!(
        pages[tools - 1..=tools + 1],
        [Section::Extras, Section::Tools, Section::BackyScanner],
        "next to Plugins and Tools"
    );
    open(&mut app);
    for words in [
        "Backy Scanner",
        "Send Trail",
        "Record what I send",
        "Protect all DMs",
        "Show the activity button",
        "Selective outbound purge",
        "Nothing recorded yet: turn on Record what I send, and what you send shows here.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Presence Lab") && !shows(&app, "Mutual Scanner"));
    assert!(
        !app.layout.prefs.send_trail.unwrap_or(false),
        "off unless turned on"
    );
    set(&mut app, Setting::Record(true));
    assert_eq!(app.layout.prefs.send_trail, Some(true));
    assert!(backcord_core::send_trail::recording());
    set(&mut app, Setting::Record(false));
    assert!(!backcord_core::send_trail::recording());
}

#[test]
fn search_and_filters_narrow_the_history() {
    let (mut app, _folder) = preview();
    open(&mut app);
    let mut photo = sent("1", 60_000, false);
    photo.media = vec!["https://cdn.discordapp.com/a.png".into()];
    let mut reply = sent("2", 3 * DAY, true);
    reply.reply = Some("9".into());
    let mut forward = sent("3", 40 * DAY, false);
    forward.forwarded = true;
    pin(&mut app, vec![photo, reply, forward]);
    assert_eq!(found(&app), ["1", "2", "3"]);
    assert!(shows(&app, "Fake Server › #general"));
    assert!(shows(&app, "Sam"));
    assert!(shows(&app, "note 2"));

    backy(&mut app, Event::Query("NOTE 3".into()));
    assert_eq!(found(&app), ["3"]);
    assert!(!shows(&app, "note 2"));
    backy(&mut app, Event::Query(String::new()));

    // With media, Forwarded, Replies.
    for (kind, id) in [(2, "1"), (3, "3"), (4, "2")] {
        backy(&mut app, Event::Kind(kind));
        assert_eq!(found(&app), [id], "kind {kind}");
    }
    backy(&mut app, Event::Kind(0));
    // Today, 7 days.
    backy(&mut app, Event::Period(0));
    assert_eq!(found(&app), ["1"]);
    backy(&mut app, Event::Period(1));
    assert_eq!(found(&app), ["1", "2"]);
    backy(&mut app, Event::Period(3));
    backy(&mut app, Event::Destination(Some("Sam".into())));
    assert_eq!(found(&app), ["2"]);
    assert!(shows(&app, "Destination: Sam"));
    backy(&mut app, Event::Destination(None));
    assert_eq!(found(&app).len(), 3);
}

#[test]
fn purge_selected_keeps_what_is_protected_and_deletes_the_rest() {
    let (mut app, _folder) = preview();
    open(&mut app);
    let mut other_dm = sent("4", 1000, true);
    other_dm.channel = "22".into();
    other_dm.recipients = vec!["32".into()];
    other_dm.place = "Alex".into();
    pin(
        &mut app,
        vec![sent("1", 1000, false), sent("2", 2000, true), other_dm],
    );
    set(&mut app, Setting::Users("31".into()));
    backy(&mut app, Event::PickShown(true));
    assert!(shows(&app, "3 selected"));
    app.client.sent.clear();
    backy(&mut app, Event::Purge);
    assert_eq!(
        purged(&app).expect("the purge goes to the core"),
        ["1", "4"],
        "a protected DM user's message stays"
    );
    assert!(shows(&app, "1 protected messages were left out."));
    let picked = &app.win.settings.get().unwrap().backy.selected;
    assert_eq!(
        picked.iter().collect::<Vec<_>>(),
        ["2"],
        "the protected stays picked"
    );

    // The card counts as each goes, and Cancel stops it.
    change(&mut app, |state| {
        state.sent_purge = Some(SentPurge {
            total: 2,
            ..SentPurge::default()
        });
    });
    app.client.apply(CoreEvent::PurgedSent {
        deleted: 1,
        skipped: 0,
        ended: false,
        error: None,
    });
    let _ = app.sync();
    assert!(shows(&app, "Running: 1 of 2"));
    app.client.sent.clear();
    backy(&mut app, Event::Stop);
    assert!(matches!(
        app.client.sent.as_slice(),
        [Command::Discord(DiscordCommand::StopPurgeSent)]
    ));
    app.client.apply(CoreEvent::PurgedSent {
        deleted: 1,
        skipped: 0,
        ended: true,
        error: None,
    });
    let _ = app.sync();
    assert!(shows(&app, "Cancelled: 1 deleted."));

    // Servers only: the DMs stay; Protect all DMs: so do they all.
    pin(
        &mut app,
        vec![sent("1", 1000, false), sent("5", 2000, true)],
    );
    set(&mut app, Setting::Users(String::new()));
    set(&mut app, Setting::Target(2));
    backy(&mut app, Event::PickShown(true));
    backy(&mut app, Event::Purge);
    assert_eq!(purged(&app).unwrap(), ["1"]);
    change(&mut app, |state| state.sent_purge = None);
    set(&mut app, Setting::Target(1));
    backy(&mut app, Event::PickShown(true));
    backy(&mut app, Event::Purge);
    assert_eq!(purged(&app).unwrap(), ["5"], "DMs only");
    change(&mut app, |state| state.sent_purge = None);
    set(&mut app, Setting::ProtectDms(true));
    app.client.sent.clear();
    backy(&mut app, Event::PickShown(true));
    backy(&mut app, Event::Purge);
    assert_eq!(purged(&app), None, "nothing left to purge");
}

#[test]
fn the_activity_clock_sits_by_the_inbox_and_lists_the_tools() {
    let (mut app, _folder) = preview();
    let tips = |app: &App| -> Vec<&'static str> {
        window_bar::bar_tools(app)
            .iter()
            .map(|tool| tool.1)
            .collect()
    };
    assert!(!tips(&app).contains(&"Backy activity"), "off unless shown");
    app.layout.prefs.backy_activity_button = Some(true);
    let shown = tips(&app);
    let clock = shown
        .iter()
        .position(|tip| *tip == "Backy activity")
        .expect("the clock");
    assert_eq!(shown.get(clock + 1), Some(&"Inbox"), "{shown:?}");

    let _ = app.update(Message::Bar(window_bar::Event::BackyActivity));
    assert!(app.backy_activity);
    assert!(shows(&app, "Backy activity"));
    assert!(shows(&app, "No tools are running."));
    change(&mut app, |state| {
        state.sent_purge = Some(SentPurge {
            total: 4,
            deleted: 1,
            ..SentPurge::default()
        });
    });
    assert!(shows(&app, "Send Trail purge"));
    assert!(shows(&app, "Running: 1 of 4"));
    let _ = app.update(Message::Backy(Popout::OpenTool));
    assert!(!app.backy_activity, "Open tool closes it");
    assert_eq!(
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section),
        Some(Section::BackyScanner)
    );
}
