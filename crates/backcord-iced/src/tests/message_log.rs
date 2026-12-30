//! Message Logger's log: its window lists what was logged, searches and
//! filters it, ignores an author, jumps to a message, and asks before it
//! clears.

use backcord_core::message_log::{self, Entry, Kind, LoggedFile};

use super::{server::discord_server, shows};
use crate::{
    app::Message,
    message_log::{Event, Who},
};

fn logged(id: &str, kind: Kind, author: (&str, &str), content: &str) -> Entry {
    Entry {
        kind,
        at: 1_700_000_000_000 + id.parse::<u64>().unwrap(),
        id: id.into(),
        channel: "11".into(),
        guild: Some("10".into()),
        place: "#general".into(),
        server: Some("Test".into()),
        author_id: author.0.into(),
        author: author.1.into(),
        bot: false,
        content: content.into(),
        edited: None,
        files: vec![],
        ghost_ping: false,
        antilog: None,
    }
}

fn log(app: &mut crate::app::App, event: Event) {
    let _ = app.update(Message::Logger(event));
}

#[test]
fn the_message_log_finds_ignores_jumps_and_clears() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let ghost = Entry {
        ghost_ping: true,
        antilog: None,
        files: vec![LoggedFile {
            name: "plan.png".into(),
            size: Some(2048),
            image: true,
            url: "https://cdn.discordapp.com/attachments/11/901/plan.png".into(),
            saved: None,
        }],
        ..logged("901", Kind::Deleted, ("20", "Bob"), "<@1> the secret plan")
    };
    let key = (ghost.id.clone(), ghost.at);
    message_log::record(ghost);
    message_log::record(Entry {
        edited: Some("hello all".into()),
        ..logged("902", Kind::Edited, ("21", "Carol"), "hello")
    });
    log(&mut app, Event::Open);
    assert!(shows(&app, "Message Log"));
    assert!(shows(&app, "<@1> the secret plan"));
    assert!(shows(&app, "Deleted · Ghost ping"));
    assert!(shows(&app, "plan.png 2 KB"));
    assert!(shows(&app, "Not saved"));
    assert!(shows(&app, "Before: hello"));
    assert!(shows(&app, "After: hello all"));

    // Searched by who wrote it, only Carol's shows.
    log(&mut app, Event::Query("carol".into()));
    assert!(!shows(&app, "<@1> the secret plan"));
    assert!(shows(&app, "After: hello all"));
    // Filtered to the ghost pings, only Bob's.
    log(&mut app, Event::Query(String::new()));
    log(&mut app, Event::Filter(3));
    assert!(shows(&app, "<@1> the secret plan"));
    assert!(!shows(&app, "After: hello all"));

    // One logged meanwhile that the search finds shows at the next look, and
    // goes as it's removed.
    log(&mut app, Event::Filter(0));
    log(&mut app, Event::Query("dave".into()));
    assert!(shows(&app, "No logged messages match."));
    let late = logged("903", Kind::Deleted, ("22", "Dave"), "too late");
    let late_key = (late.id.clone(), late.at);
    message_log::record(late);
    log(&mut app, Event::Tick);
    assert!(shows(&app, "too late"));
    assert!(!shows(&app, "No logged messages match."));
    log(&mut app, Event::Remove(late_key));
    assert!(!shows(&app, "too late"));
    assert!(shows(&app, "No logged messages match."));
    log(&mut app, Event::Query(String::new()));

    // Ignore user leaves Bob out from now on, as Settings' field writes it.
    log(&mut app, Event::Ignore(key.clone(), Who::User));
    log(&mut app, Event::Ignore(key.clone(), Who::Server));
    assert_eq!(app.layout.prefs.message_log_users.as_deref(), Some("20"));
    assert_eq!(app.layout.prefs.message_log_servers.as_deref(), Some("10"));
    assert!(message_log::with_settings(|settings| {
        settings.ignores(Some("10"), "11", "20", false)
    }));

    // Clear log asks first.
    log(&mut app, Event::Clear);
    assert!(shows(
        &app,
        "Clear the whole log? The files it kept are deleted too."
    ));
    log(&mut app, Event::ConfirmClear(false));
    assert_eq!(message_log::entries().len(), 2);

    // Jump to message opens its channel, and closes the log.
    log(&mut app, Event::Jump(key));
    assert!(app.message_log.is_none());
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some("discord:10:11")
    );

    log(&mut app, Event::Open);
    log(&mut app, Event::Clear);
    log(&mut app, Event::ConfirmClear(true));
    assert!(message_log::entries().is_empty());
    assert!(shows(
        &app,
        "Nothing logged yet: messages deleted or edited show here."
    ));
    crate::message_log::apply(&crate::layout::Prefs::default());
}
