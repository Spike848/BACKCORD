//! Backy Scanner: its page under PLUGINS, in order; Presence Lab following
//! people BACKCORD knows, picked from those it offers, and keeping their
//! sessions, one already in voice at once; Mutual Scanner reading only the
//! cache, its Load profile the one request; Send Trail's history
//! searched and filtered; Purge selected keeping what Settings protect and
//! handing the rest to the core's deletion, its card counting and
//! cancelling; and Backy activity's clock by the Inbox with its popout.

use backcord_core::{
    application::SentPurge,
    chat::{Command, DiscordCommand, Event as CoreEvent},
    send_trail::Record,
};

use iced_test::Simulator;

use super::{change, present, preview, shows};
use crate::{
    app::{App, Message},
    backy::{Event, Popout, Setting},
    settings::{Event as SettingsEvent, Pref, Section},
    window_bar,
};

const DAY: u64 = 24 * 60 * 60 * 1000;

/// Settings on one of Backy's pages, in a window tall enough for it.
fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 16000.0;
    window_bar::fit_window(app);
    let _ = app.update(Message::Settings(SettingsEvent::Open(section)));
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
fn backys_pages_are_listed_under_plugins_each_with_its_own_tool() {
    let (mut app, _folder) = preview();
    let pages: Vec<Section> = crate::settings::pages().map(|page| page.0).collect();
    let tools = pages
        .iter()
        .position(|page| *page == Section::Tools)
        .expect("Tools");
    assert_eq!(
        pages[tools - 1..=tools + 4],
        [
            Section::Extras,
            Section::Tools,
            Section::BackyScanner,
            Section::BackyPresenceLab,
            Section::BackySendTrail,
            Section::Stalking
        ],
        "next to Plugins and Tools, in this order"
    );
    // Each page its own tool, and none of the others'.
    for (section, shown, apart) in [
        (
            Section::BackyScanner,
            &["Backy Scanner", "Scan cached members", "Refresh from cache"][..],
            &[
                "Log presence changes",
                "Record what I send",
                "Stalking settings",
            ][..],
        ),
        (
            Section::BackyPresenceLab,
            &[
                "Backy Presence Lab",
                "Log sessions of the people I follow",
                "Log presence changes",
            ],
            &[
                "Scan cached members",
                "Record what I send",
                "Stalking settings",
            ],
        ),
        (
            Section::BackySendTrail,
            &[
                "Backy Send Trail",
                "Record what I send",
                "Protect all DMs",
                "Show the activity button",
                "Selective outbound purge",
                "Nothing recorded yet: turn on Record what I send, and what you send shows here.",
            ],
            &[
                "Scan cached members",
                "Log presence changes",
                "Stalking settings",
            ],
        ),
    ] {
        open(&mut app, section);
        for words in shown {
            assert!(present(&app, words), "{section:?}: {words}");
        }
        for words in apart {
            assert!(!present(&app, words), "{section:?} without {words}");
        }
    }
    // A search finds each by its tool's old name too.
    for (words, page) in [
        ("mutual scanner", "Backy Scanner"),
        ("presence lab", "Backy Presence Lab"),
        ("send trail", "Backy Send Trail"),
        ("stalking log", "Stalking"),
    ] {
        let _ = app.update(Message::Settings(SettingsEvent::Search(words.into())));
        assert!(present(&app, page), "{words} finds {page}");
    }
    let _ = app.update(Message::Settings(SettingsEvent::Search(String::new())));
    let prefs = &app.layout.prefs;
    assert!(
        !prefs.presence_lab.unwrap_or(false) && !prefs.mutual_scanner.unwrap_or(false),
        "each off unless turned on"
    );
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
    open(&mut app, Section::BackySendTrail);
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
    // What was found isn't kept past the records it was found in.
    backy(&mut app, Event::Query("note".into()));
    assert_eq!(found(&app).len(), 3);
    pin(&mut app, vec![sent("7", 60_000, false)]);
    assert_eq!(found(&app), ["7"]);
}

/// The lab's picker is made again at a tick once someone else is known, and
/// not before.
#[test]
fn the_labs_picker_follows_the_friends_at_a_tick() {
    use crate::backy::LabEvent as Lab;

    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyPresenceLab);
    lab(&mut app, Lab::Adding("zoe".into()));
    let picker = |app: &App| -> Vec<String> {
        let settings = app.win.settings.get().expect("Settings open");
        let picker = settings.backy.lab.picker.iter();
        picker.map(|known| known.name.clone()).collect()
    };
    assert!(picker(&app).is_empty());
    backy(&mut app, Event::Tick);
    assert!(picker(&app).is_empty());
    change(&mut app, |state| {
        let mut zoe = state.friends.first().expect("a friend").clone();
        zoe.id = "990071".into();
        zoe.name = "Zoe".into();
        state.friends.push(zoe);
    });
    backy(&mut app, Event::Tick);
    assert_eq!(picker(&app), ["Zoe"]);
}

#[test]
fn purge_selected_keeps_what_is_protected_and_deletes_the_rest() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::BackySendTrail);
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
    assert!(shows(&app, "3 SELECTED"));
    app.client.sent.clear();
    backy(&mut app, Event::Purge);
    assert_eq!(purged(&app), None, "it asks first");
    backy(&mut app, Event::ConfirmPurge(false));
    assert_eq!(purged(&app), None);
    backy(&mut app, Event::Purge);
    backy(&mut app, Event::ConfirmPurge(true));
    assert_eq!(
        purged(&app).expect("the purge goes to the core"),
        ["1", "4"],
        "a protected DM user's message stays"
    );
    assert!(shows(&app, "1 protected message was left out."));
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
    backy(&mut app, Event::ConfirmPurge(true));
    assert_eq!(purged(&app).unwrap(), ["1"]);
    change(&mut app, |state| state.sent_purge = None);
    set(&mut app, Setting::Target(1));
    backy(&mut app, Event::PickShown(true));
    backy(&mut app, Event::Purge);
    backy(&mut app, Event::ConfirmPurge(true));
    assert_eq!(purged(&app).unwrap(), ["5"], "DMs only");
    change(&mut app, |state| state.sent_purge = None);
    set(&mut app, Setting::ProtectDms(true));
    app.client.sent.clear();
    backy(&mut app, Event::PickShown(true));
    backy(&mut app, Event::Purge);
    backy(&mut app, Event::ConfirmPurge(true));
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
        Some(Section::BackySendTrail),
        "the purge's own page"
    );
}

/// A Discord account, Alice ("1"), with a server, Test, whose members
/// BACKCORD knows: Cara ("3"), Dave ("4", her friend), Gus ("6"), Hal
/// ("7") and Owen ("99").
fn linked(app: &mut App) {
    app.client.app = backcord_core::application::member_server(&["30"]);
    app.client.app.state.preview = true;
    app.client.app.state.discord_user = Some("1".into());
    change(app, |_| {});
}

/// The Discord server of `member_server`, as the window names it.
fn test_server(app: &App) -> String {
    app.client
        .state()
        .servers
        .iter()
        .find(|server| server.name == "Test")
        .map(|server| server.id.clone())
        .expect("the test server")
}

fn lab(app: &mut App, event: crate::backy::LabEvent) {
    backy(app, Event::Lab(event));
}

#[test]
fn presence_lab_follows_people_known_and_keeps_their_sessions_here() {
    use crate::backy::LabEvent as Lab;
    use backcord_core::presence_lab::{self, Place};

    let (mut app, _folder) = preview();
    // Alice, "1", is this account; Cara, "3", and Gus, "6", members.
    linked(&mut app);
    open(&mut app, Section::BackyPresenceLab);
    assert!(
        crate::backy::lab_rows(&app, "6").is_empty(),
        "no menu row while it's off"
    );
    set(&mut app, Setting::Lab(true));
    app.client.sent.clear();
    lab(&mut app, Lab::Adding(String::new()));

    lab(&mut app, Lab::Adding("12345".into()));
    lab(&mut app, Lab::Add);
    assert!(shows(
        &app,
        "BACKCORD doesn't know anyone with that ID yet: open their profile or a chat with them first."
    ));
    lab(&mut app, Lab::Adding(String::new()));
    // The picker offers Dave, a friend, before anything is typed, and
    // Cara, a member BACKCORD knows, for her name's start.
    assert!(shows(&app, "SUGGESTIONS"));
    assert!(shows(&app, "Dave"));
    // Add with nothing typed follows nobody, not the picker's first.
    lab(&mut app, Lab::Add);
    assert!(shows(&app, "Write a user ID."));
    lab(&mut app, Lab::Adding("Ca".into()));
    assert!(shows(&app, "MATCHES"));
    assert!(shows(&app, "Cara"));
    assert!(shows(&app, "Member"));
    lab(&mut app, Lab::Pick("3".into()));
    assert!(shows(&app, "Added Cara."));
    assert!(shows(&app, "ACTIVE"));

    // Add to Presence Lab, from Gus's menu, but not for Cara, followed.
    let rows = crate::backy::lab_rows(&app, "6");
    assert_eq!(rows.len(), 1);
    assert!(crate::backy::lab_rows(&app, "3").is_empty());
    let _ = crate::backy::lab_menu_act(&mut app, "6", iced::Task::none());
    let followed = |app: &App| -> Vec<String> {
        app.win
            .settings
            .get()
            .unwrap()
            .backy
            .lab
            .people()
            .iter()
            .map(|person| person.id.clone())
            .collect()
    };
    assert_eq!(followed(&app), ["3", "6"]);

    // Dave, in Lounge since the data came, has his session at once.
    lab(&mut app, Lab::Adding("dav".into()));
    lab(&mut app, Lab::Add);
    assert!(shows(&app, "Added Dave."));
    assert!(
        presence_lab::sessions()
            .iter()
            .any(|session| session.user == "4" && session.ongoing()),
        "already in voice: open at once"
    );
    assert_eq!(followed(&app), ["3", "6", "4"]);

    // Cara, active, in voice is a session; Gus, paused, isn't.
    lab(&mut app, Lab::Toggle("6".into()));
    assert!(shows(&app, "PAUSED"));
    let lounge = Place {
        channel_id: "12".into(),
        server: "Test".into(),
        channel: "Lounge".into(),
    };
    let now = backcord_core::clock::now_ms();
    assert!(presence_lab::change(|kept| kept.voice(
        "3",
        Some(&lounge),
        now
    )));
    assert!(!presence_lab::change(|kept| kept.voice(
        "6",
        Some(&lounge),
        now
    )));
    backy(&mut app, Event::Tick);
    assert!(shows(&app, "Test › Lounge"));
    assert!(shows(&app, "Activity history"));
    assert!(shows(&app, "Live cadence"));

    // A session written in by hand.
    lab(&mut app, Lab::ManualFor(0));
    lab(&mut app, Lab::Server("Test".into()));
    lab(&mut app, Lab::Channel("Den".into()));
    lab(&mut app, Lab::Start("someday".into()));
    lab(&mut app, Lab::AddSession);
    assert!(shows(
        &app,
        "Write the start as dd/mm/yyyy hh:mm, or leave it empty for now."
    ));
    lab(&mut app, Lab::Start(String::new()));
    lab(&mut app, Lab::Minutes("45".into()));
    lab(&mut app, Lab::ManualNotes("practice".into()));
    lab(&mut app, Lab::AddSession);
    assert!(shows(&app, "Session added for Cara."));
    assert!(shows(&app, "Test › Den"));
    assert!(shows(&app, "2 sessions in 14 days"));
    lab(&mut app, Lab::Query("practice".into()));
    let found = &app.win.settings.get().unwrap().backy.lab.found();
    assert_eq!(found.len(), 1);
    let manual = found[0].id;
    lab(&mut app, Lab::Query(String::new()));
    lab(&mut app, Lab::RemoveSession(manual));
    assert!(shows(&app, "1 session in 14 days"), "its Remove");
    assert!(app.client.sent.is_empty(), "Discord is asked nothing");
    // The avatars shown are asked for as the member lists' are.
    let pictures = crate::backy::pictures(&app);
    for person in app.win.settings.get().unwrap().backy.lab.people() {
        if let Some(avatar) = &person.avatar {
            assert!(pictures.contains(avatar), "{}'s avatar", person.name);
        }
    }

    // Past the last one followed, the Person choice shows the last, and
    // the session is theirs.
    lab(&mut app, Lab::ManualFor(7));
    lab(&mut app, Lab::AddSession);
    assert!(shows(&app, "Session added for Dave."));

    lab(&mut app, Lab::Clear);
    lab(&mut app, Lab::ConfirmClear(true));
    assert!(followed(&app).is_empty());
    assert!(shows(&app, "No sessions yet."));
}

/// Off, the lab isn't read: Add says it needs turning on, rather than that
/// it added someone, and the page doesn't call it empty.
#[test]
fn presence_lab_off_adds_nobody_and_says_so() {
    use crate::backy::LabEvent as Lab;

    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyPresenceLab);
    assert!(!shows(&app, "No one followed yet"));
    assert!(!shows(&app, "No sessions yet."));
    lab(&mut app, Lab::Pick("3".into()));
    assert!(!shows(&app, "Added Cara."));
    assert!(shows(&app, "Turn it on to use this."));
    lab(&mut app, Lab::AddSession);
    assert!(!shows(&app, "Follow someone first."));
}

/// Held by the tests that read Mutual Scanner's runs and matches, which the
/// process has once: a run of another's would come among them.
static SCANNER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn mutual_scanner_lists_cached_members_with_mutuals_and_asks_discord_nothing() {
    use crate::backy::MutualEvent as Mutual;

    let _alone = SCANNER.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyScanner);
    assert!(shows(&app, "Test"), "the servers to choose");
    let server = test_server(&app);
    let scanner = |app: &App| -> Vec<String> {
        app.win
            .settings
            .get()
            .unwrap()
            .backy
            .mutual
            .found
            .iter()
            .map(|found| found.name.clone())
            .collect()
    };
    // Off, Refresh from cache does nothing.
    backy(&mut app, Event::Mutual(Mutual::Refresh));
    assert!(
        app.win
            .settings
            .get()
            .unwrap()
            .backy
            .mutual
            .scanned
            .is_none()
    );

    set(&mut app, Setting::Mutual(true));
    set(&mut app, Setting::MutualServer(server.clone()));
    assert_eq!(app.layout.prefs.mutual_scanner_servers, [server]);
    // Cara's and Dave's profiles, opened: another server, a mutual friend.
    // What's learned is the process's: a test that signs out meanwhile
    // clears it, so it's learned again before each look.
    let learn = || {
        backcord_core::mutual_scanner::learn(
            "3",
            vec![("77".into(), "Elsewhere".into())],
            vec![("4".into(), "Dave".into())],
        );
        backcord_core::mutual_scanner::learn("4", Vec::new(), vec![("3".into(), "Cara".into())]);
    };
    learn();
    app.client.sent.clear();
    backy(&mut app, Event::Mutual(Mutual::Refresh));
    assert!(app.client.sent.is_empty(), "no request: the cache alone");
    assert_eq!(
        scanner(&app),
        ["Cara", "Dave"],
        "Gus, Hal, Owen share nothing more"
    );
    assert!(shows(&app, "2 matches in Test"));
    assert!(shows(&app, "Servers in common: Test, Elsewhere"));
    assert!(shows(&app, "Mutuals: Dave"));
    assert!(shows(&app, "1 mutual"));
    assert!(shows(&app, "Already your friend"));

    set(&mut app, Setting::MutualSkipFriends(true));
    learn();
    backy(&mut app, Event::Mutual(Mutual::Refresh));
    assert_eq!(scanner(&app), ["Cara"], "Dave is a friend already");
    assert!(app.client.sent.is_empty());
    let runs = app.win.settings.get().unwrap().backy.mutual.runs();
    assert!(runs.len() >= 2);
    assert_eq!(
        (runs[0].servers.as_slice(), runs[0].matches),
        (&["Test".to_owned()][..], 1)
    );
    let ran = runs.len();
    backy(&mut app, Event::Mutual(Mutual::Tab(1)));
    assert!(shows(&app, "Run history"));
    assert!(shows(&app, "1 match"));

    // A profile that comes, Gus's here, fills the matches in by itself,
    // with no run kept and nothing more asked.
    app.client.sent.clear();
    set(&mut app, Setting::MutualSkipFriends(false));
    learn();
    backcord_core::mutual_scanner::learn("6", Vec::new(), vec![("4".into(), "Dave".into())]);
    backy(&mut app, Event::Tick);
    assert!(scanner(&app).contains(&"Gus".to_owned()));
    assert_eq!(
        app.win.settings.get().unwrap().backy.mutual.runs().len(),
        ran
    );
    assert!(
        app.client
            .sent
            .iter()
            .all(|command| matches!(command, Command::Discord(DiscordCommand::Pictures(_)))),
        "no request of its own"
    );
    backy(&mut app, Event::Mutual(Mutual::Tab(2)));
    assert!(shows(&app, "Profile cache"));
    assert!(shows(&app, "0 servers · 1 mutual friend"));

    // Load profile: that one person's profile opens and is fetched, the
    // only request, made by the click.
    app.client.app.state.preview = false;
    backy(
        &mut app,
        Event::Mutual(Mutual::LoadProfile("10".into(), "3".into())),
    );
    let asked: Vec<&Command> = app
        .client
        .sent
        .iter()
        .filter(|command| !matches!(command, Command::Discord(DiscordCommand::Pictures(_))))
        .collect();
    let profiles = asked
        .iter()
        .filter(|command| {
            matches!(
                command,
                Command::Discord(DiscordCommand::Profile { room, user, .. })
                    if room == "discord:10:0" && user == "3"
            )
        })
        .count();
    assert_eq!(profiles, 1, "one profile request, made by the click");
    // Anything else is what the full profile opened asks of its own, as it
    // does from a click on a name: Cara's activity tab, nobody else's.
    assert!(asked.iter().all(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Profile { user, .. })
            | Command::Discord(DiscordCommand::ProfileRecent { user })
            if user == "3"
    )));
    assert!(
        app.client
            .state()
            .profile
            .as_ref()
            .is_some_and(|view| view.large)
    );
}

#[test]
fn stalking_asks_first_then_stalks_from_the_menu_and_tells_without_asking_discord() {
    use crate::backy::StalkingEvent as Stalk;
    use backcord_core::stalking::{self, Notice, Switch};

    let (mut app, _folder) = preview();
    // Alice, "1", is this account; Gus, "6", a member.
    linked(&mut app);
    open(&mut app, Section::Stalking);
    assert!(shows(&app, "Stalking settings"), "its own page");
    assert!(!present(&app, "Send Trail"), "apart from Backy Scanner's");
    // The warning heads the page, word for word.
    assert!(shows(&app, "Authorized and responsible use only."));
    for paragraph in crate::backy::STALKING_WARNING {
        assert!(shows(&app, paragraph));
    }
    assert!(
        crate::backy::stalk_rows(&app, "6").is_empty(),
        "no menu row while it's off"
    );
    app.client.sent.clear();

    // Turned on the first time, it asks first; Cancel leaves it off.
    let stalk = |app: &mut App, event: Stalk| backy(app, Event::Stalking(event));
    stalk(&mut app, Stalk::Turn(true));
    assert!(shows(&app, "Enable Stalking?"));
    assert!(shows(&app, "API abuse risk:"));
    assert_eq!(app.layout.prefs.stalking, None, "not before the answer");
    stalk(&mut app, Stalk::Confirm(false));
    assert!(!shows(&app, "Enable Stalking?"));
    assert_eq!(app.layout.prefs.stalking, None);
    stalk(&mut app, Stalk::Turn(true));
    stalk(&mut app, Stalk::Confirm(true));
    assert_eq!(app.layout.prefs.stalking, Some(true));
    assert_eq!(app.layout.prefs.stalking_warned, Some(true));
    // Off and on again: it asked once.
    stalk(&mut app, Stalk::Turn(false));
    assert_eq!(app.layout.prefs.stalking, Some(false));
    stalk(&mut app, Stalk::Turn(true));
    assert!(!shows(&app, "Enable Stalking?"));
    assert_eq!(app.layout.prefs.stalking, Some(true));

    // Stalk and Unstalk, from Gus's menu; none for this account.
    assert!(crate::backy::stalk_rows(&app, "1").is_empty());
    let label = |app: &App| -> Vec<String> {
        crate::backy::stalk_rows(app, "6")
            .iter()
            .map(|row| row.label.to_string())
            .collect()
    };
    assert_eq!(label(&app), ["Stalk"]);
    let _ = crate::backy::stalk_menu_act(&mut app, "6", iced::Task::none());
    assert_eq!(app.layout.prefs.stalking_targets.as_deref(), Some("6"));
    assert_eq!(label(&app), ["Unstalk"]);
    assert!(shows(&app, "Gus"), "the target's card");
    assert_eq!(
        crate::backy::stalking_settings(&app.layout.prefs).map(|settings| settings.targets),
        Some(vec!["6".to_owned()]),
        "what the core is handed stalks Gus"
    );
    let _ = crate::backy::stalk_menu_act(&mut app, "6", iced::Task::none());
    assert_eq!(app.layout.prefs.stalking_targets.as_deref(), Some(""));
    assert_eq!(label(&app), ["Stalk"]);
    let _ = crate::backy::stalk_menu_act(&mut app, "6", iced::Task::none());
    // Unstalk on the page too.
    stalk(&mut app, Stalk::Unstalk("6".into()));
    assert_eq!(app.layout.prefs.stalking_targets.as_deref(), Some(""));
    set(&mut app, Setting::StalkingTargets("6, 7".into()));
    assert_eq!(
        crate::backy::stalking_targets(&app.layout.prefs),
        ["6", "7"]
    );
    // Its menu item turned off: no row.
    set(
        &mut app,
        Setting::StalkingSwitch(Switch::StalkContext, false),
    );
    assert!(crate::backy::stalk_rows(&app, "6").is_empty());

    // What it tells of goes to the notifications, titled Stalking.
    stalking::push_notice(Notice {
        user: "6".into(),
        name: "gus".into(),
        words: "gus is now online".into(),
        room: None,
    });
    let _ = app.update(Message::StalkingTick);
    let alerts = app.client.take_alerts();
    assert!(
        alerts
            .iter()
            .any(|alert| alert.title == "Stalking" && alert.body == "gus is now online")
    );
    // Logging is off by default, and the viewer says so.
    assert!(shows(&app, "Logging is off."));
    assert!(app.client.sent.is_empty(), "nothing asked of Discord");
}

/// Stalking's logs are sealed on disk: the page offers them in the clear, and
/// says how that went even once Settings are closed.
#[test]
fn stalkings_logs_are_exported_and_the_answer_outlives_the_page() {
    use crate::backy::StalkingEvent as Stalk;

    let (mut app, _folder) = preview();
    open(&mut app, Section::Stalking);
    assert!(shows(&app, "Open Stalking Folder"));
    assert!(shows(&app, "Export Logs"));
    let said = |app: &App| app.client.state().notice.clone();
    let before = said(&app);
    let exported = |words: Option<&str>| Event::Stalking(Stalk::Exported(words.map(Into::into)));
    backy(&mut app, exported(None));
    assert_eq!(said(&app), before, "cancelled, it says nothing");
    backy(&mut app, exported(Some("on the page")));
    assert_eq!(said(&app).as_deref(), Some("on the page"));
    let _ = app.update(Message::Settings(SettingsEvent::Close));
    backy(&mut app, exported(Some("after it")));
    assert_eq!(said(&app).as_deref(), Some("after it"));
}

/// Backy Scanner's Export and analyse runs Member Export's export of a
/// chosen server (its profile requests, then its file) and reads the
/// export back in; Import an export reads in one made before. Both feed
/// the scanner, and the matches made again as profiles say more.
#[test]
fn backy_scanner_reads_member_exports_in() {
    use crate::backy::MutualEvent as Mutual;
    use backcord_core::member_profiles::Profile;
    use std::collections::HashMap;

    let _alone = SCANNER.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyScanner);
    let server = test_server(&app);
    let mutual = |app: &App| {
        let backy = &app.win.settings.get().expect("Settings open").backy;
        (
            backy
                .mutual
                .found
                .iter()
                .map(|found| found.name.clone())
                .collect::<Vec<_>>(),
            backy.mutual.note.clone(),
        )
    };
    // Off, or the server not chosen, there's no Export and analyse.
    assert!(!shows(&app, "Export and analyse"));
    // Nor is an export read in.
    backy(
        &mut app,
        Event::Mutual(Mutual::Imported(Some(("off.json".into(), "[]".into())))),
    );
    assert_eq!(mutual(&app).1.as_deref(), Some("Turn it on to use this."));
    set(&mut app, Setting::Mutual(true));
    set(&mut app, Setting::MutualServer(server.clone()));
    assert!(shows(&app, "Export and analyse"));
    app.client.sent.clear();
    backy(
        &mut app,
        Event::Mutual(Mutual::ExportAnalyse(server.clone())),
    );
    assert!(
        app.client.sent.is_empty(),
        "the export's own requests, none of the window's"
    );

    // What the export's profile requests brought: Ivo, a member too here,
    // shares a friend.
    let (guild, place, mut members) = app.client.app.mutual_export(&server).expect("Test");
    assert_eq!((guild.as_str(), place.as_str()), ("10", "Test"));
    assert!(
        members.iter().any(|member| member.name == "Hal"),
        "the members held"
    );
    let mut ivo = members[0].clone();
    (ivo.id, ivo.name) = ("8803".into(), "Ivo".into());
    members.push(ivo);
    let ivos = Profile {
        mutual_friends: vec![("4".into(), "Dave".into())],
        ..Profile::default()
    };
    let out = crate::settings::tool_plugins::MembersOut::new(
        members,
        place,
        Some(HashMap::from([("8803".to_owned(), ivos)])),
        Some(guild),
    );
    let written: serde_json::Value =
        serde_json::from_str(&out.json()).expect("Member Export's JSON");
    let find = |id: &str| {
        written
            .as_array()
            .and_then(|list| list.iter().find(|member| member["id"] == id))
            .cloned()
            .expect("in the file")
    };
    assert_eq!(find("8803")["server_id"], "10");
    assert_eq!(find("8803")["mutual_friends"][0]["name"], "Dave");
    assert!(
        find("7")["mutual_friends"].is_null(),
        "Hal's profile didn't come"
    );
    let account = app.client.state().discord_user.clone();
    backy(
        &mut app,
        Event::Mutual(Mutual::Exported(account, Box::new(out))),
    );
    let (found, note) = mutual(&app);
    assert!(found.contains(&"Ivo".to_owned()), "{found:?}");
    assert!(note.is_some_and(|note| note.contains("with their profiles")));
    let runs = app.win.settings.get().unwrap().backy.mutual.runs();
    assert_eq!(runs[0].servers, ["Test"]);

    // An export made before, picked: its members join the scan.
    let before = serde_json::json!([
        { "id": "8801", "display_name": "Ivy", "bot": false, "server_id": "10",
          "mutual_servers": [], "mutual_friends": [{ "id": "4", "name": "Dave" }] },
        { "id": "8802", "display_name": "Jo", "bot": false, "server_id": "10",
          "mutual_servers": [], "mutual_friends": [] }
    ])
    .to_string();
    backy(
        &mut app,
        Event::Mutual(Mutual::Imported(Some(("members-test.json".into(), before)))),
    );
    let (found, _) = mutual(&app);
    assert_eq!(found, ["Ivy"], "Jo shares nothing");
    let runs = app.win.settings.get().unwrap().backy.mutual.runs();
    assert_eq!(runs[0].servers, ["members-test.json"]);
    // Jo's profile, opened later, says more: the matches are made again.
    backcord_core::mutual_scanner::learn("8802", Vec::new(), vec![("3".into(), "Cara".into())]);
    backy(&mut app, Event::Tick);
    assert_eq!(mutual(&app).0, ["Ivy", "Jo"]);
    // A file that isn't an export says so.
    backy(
        &mut app,
        Event::Mutual(Mutual::Imported(Some((
            "notes.json".into(),
            "hello".into(),
        )))),
    );
    assert!(
        mutual(&app)
            .1
            .is_some_and(|note| note.starts_with("Couldn't read the export"))
    );
    assert!(
        app.client
            .sent
            .iter()
            .all(|command| matches!(command, Command::Discord(DiscordCommand::Pictures(_))))
    );
}

/// Export and analyse finishing after Settings closed still reads its
/// members in, keeping its run, rather than losing what it asked for.
#[test]
fn an_export_done_with_settings_closed_is_still_read_in() {
    use crate::backy::MutualEvent as Mutual;

    let _alone = SCANNER.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyScanner);
    set(&mut app, Setting::Mutual(true));
    let server = test_server(&app);
    let (guild, _, members) = app.client.app.mutual_export(&server).expect("Test");
    let _ = app.update(Message::Settings(SettingsEvent::Close));
    assert!(app.win.settings.get().is_none(), "Settings closed");
    let place = "Closed while exporting";
    let out = crate::settings::tool_plugins::MembersOut::new(
        members,
        place.into(),
        Some(std::collections::HashMap::new()),
        Some(guild),
    );
    let account = app.client.state().discord_user.clone();
    backy(
        &mut app,
        Event::Mutual(Mutual::Exported(account, Box::new(out))),
    );
    assert!(
        backcord_core::mutual_scanner::runs()
            .iter()
            .any(|run| run.servers == [place]),
        "its run kept"
    );
}

/// Export and analyse ending once another account was switched to isn't
/// read in: whom the one left shares friends with isn't the next one's.
#[test]
fn an_export_of_the_account_left_isnt_read_in() {
    use crate::backy::MutualEvent as Mutual;
    use backcord_core::member_profiles::Profile;

    let _alone = SCANNER.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, _folder) = preview();
    linked(&mut app);
    open(&mut app, Section::BackyScanner);
    set(&mut app, Setting::Mutual(true));
    let server = test_server(&app);
    let (guild, _, mut members) = app.client.app.mutual_export(&server).expect("Test");
    members.truncate(1);
    members[0].id = "8899".into();
    let theirs = Profile {
        mutual_friends: vec![("4".into(), "Dave".into())],
        ..Profile::default()
    };
    let place = "Exported by the account left";
    let out = crate::settings::tool_plugins::MembersOut::new(
        members,
        place.into(),
        Some(std::collections::HashMap::from([(
            "8899".to_owned(),
            theirs,
        )])),
        Some(guild),
    );
    let left = app.client.state().discord_user.clone();
    app.client.app.state.discord_user = Some("2".into());
    // With its page open, and with Settings closed.
    for closed in [false, true] {
        if closed {
            let _ = app.update(Message::Settings(SettingsEvent::Close));
            assert!(app.win.settings.get().is_none(), "Settings closed");
        }
        backy(
            &mut app,
            Event::Mutual(Mutual::Exported(left.clone(), Box::new(out.clone()))),
        );
        assert!(
            !backcord_core::mutual_scanner::learned()
                .iter()
                .any(|(user, _)| user == "8899")
        );
        assert!(
            !backcord_core::mutual_scanner::runs()
                .iter()
                .any(|run| run.servers == [place])
        );
    }
}

/// Backy Scanner's and Stalking's pages drawn in the dark theme and the
/// light one, to the folder `BACKCORD_FREE_LAYOUT_SNAPS` names, to look at;
/// nothing without it.
#[test]
fn the_backy_pages_draw_to_look_at() {
    let Ok(snaps) = std::env::var("BACKCORD_FREE_LAYOUT_SNAPS") else {
        return;
    };
    for theme in ["dark", "light"] {
        let (mut app, _folder) = preview();
        linked(&mut app);
        app.shell.frame = iced::Size::new(1280.0, 2600.0);
        window_bar::fit_window(&mut app);
        // Light: BACKDOOR with light grounds and dark inks, as a theme of
        // one's own.
        use backcord_core::theme::Colour;
        let mut light = backcord_core::theme::BACKDOOR;
        backcord_core::theme::set_dark(&mut light, false);
        for (slot, rgb) in [
            (&mut light.rail, 0xe3e5e8),
            (&mut light.sidebar, 0xf2f3f5),
            (&mut light.panel, 0xf2f3f5),
            (&mut light.chat, 0xffffff),
            (&mut light.stage, 0xffffff),
            (&mut light.raised, 0xffffff),
            (&mut light.field, 0xebedef),
            (&mut light.sunken, 0xe3e5e8),
            (&mut light.hover, 0xe0e1e5),
            (&mut light.active, 0xd4d7dc),
            (&mut light.row_hover, 0xebedef),
            (&mut light.line, 0xd8dadd),
            (&mut light.edge, 0xd0d3d8),
            (&mut light.outline, 0xc4c9ce),
            (&mut light.outline_chat, 0xc4c9ce),
            (&mut light.outline_field, 0xc4c9ce),
            (&mut light.text, 0x060607),
            (&mut light.secondary, 0x4e5058),
            (&mut light.muted, 0x5c5e66),
            (&mut light.faint, 0x80848e),
            (&mut light.accent_soft, 0xfde8e8),
            (&mut light.overlay, 0x000000),
            (&mut light.button_default, 0xd4d7dc),
            (&mut light.button_default_hover, 0xc4c9ce),
        ] {
            *slot = Colour::rgb(rgb);
        }
        app.themes.custom.push(backcord_core::theme::Custom {
            id: "custom:1".into(),
            name: "Light".into(),
            base: "backdoor",
            theme: light,
        });
        let id = if theme == "light" {
            "custom:1"
        } else {
            "backdoor"
        };
        let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Appearance)));
        let _ = app.update(Message::Settings(SettingsEvent::Theme(
            crate::settings::appearance::Event::Choose(id.into()),
        )));
        for (section, name) in [
            (Section::BackyScanner, "backy-scanner"),
            (Section::BackyPresenceLab, "backy-presence-lab"),
            (Section::BackySendTrail, "backy-send-trail"),
            (Section::Stalking, "stalking"),
        ] {
            let _ = app.update(Message::Settings(SettingsEvent::Open(section)));
            // The settings alone, as the window draws them once they're open.
            let settings = app.win.settings.get().expect("Settings open");
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                app.shell.frame,
                crate::settings::view(settings, app.ctx()),
            );
            let (width, height, rgba) = super::drawn(&mut ui);
            image::RgbaImage::from_raw(width, height, rgba)
                .expect("the picture")
                .save(format!("{snaps}/{name}-{theme}.png"))
                .expect("saved");
        }
    }
}
