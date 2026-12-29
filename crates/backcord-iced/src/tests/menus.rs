//! Places' and people's menus with their submenus: a server's notification
//! choices and what each sends, the bell's and a channel's alike, a submenu
//! beside its row (turned to the other side without room) that the pointer
//! and the keys open and close, roles ticked in place, the servers to
//! invite someone to, the choices that ask first, and a server's events
//! menu.

use backcord_core::{
    application::{Action, MUTE_TIMES, Navigation, member_server, with_clubs},
    backcord_discord::ready,
    chat::{Command, DiscordCommand, Muting, NotificationChange, NotifyLevel},
};
use iced::{
    Point, Rectangle, Settings,
    keyboard::{self, key},
};
use iced_test::{Simulator, selector::Candidate};

use super::{interact, preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    controls::Check,
};

const SERVER: &str = "discord:10";
const GENERAL: &str = "discord:10:11";
const TALK: &str = "discord:10:4";

/// The open menu's rows: each one's label, subtitle and tick.
fn rows(app: &App) -> Vec<(String, String, Check)> {
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| {
            let subtitle = row.subtitle.as_deref().unwrap_or_default();
            (row.label.to_string(), subtitle.to_owned(), row.check)
        })
        .collect()
}

fn labels(app: &App) -> Vec<String> {
    rows(app).into_iter().map(|row| row.0).collect()
}

/// The labels of the submenu of the row labelled `label`, and their ticks.
fn submenu(app: &App, label: &str) -> Vec<(String, Check)> {
    let menu = app.win.menu.as_ref().expect("a menu");
    let row = menu
        .rows
        .iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no {label:?}"));
    row.submenu
        .iter()
        .map(|row| (row.label.to_string(), row.check))
        .collect()
}

/// The place's menu, every section unfolded.
fn open_place(app: &mut App, id: &str, at: Point, header: bool) {
    let _ = crate::place_menus::open_place_menu(app, id, at, header);
    crate::menu_folds::unfold_all(app);
}

fn index(app: &App, label: &str) -> usize {
    labels(app)
        .iter()
        .position(|row| row == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
}

/// The notification changes the core sent Discord since this was last
/// asked.
fn changes(app: &mut App) -> Vec<(String, NotificationChange)> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Notifications { place, change, .. }) => {
                Some((place, change))
            }
            _ => None,
        })
        .collect()
}

fn key(app: &mut App, named: key::Named) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(named),
        keyboard::Modifiers::default(),
    ));
}

/// Where the text `label` shows in the window.
fn bounds(app: &App, label: &str) -> Rectangle {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let mut found = None;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == label
        {
            found = Some(bounds);
        }
        None::<()>
    });
    found.unwrap_or_else(|| panic!("{label:?} isn't in view"))
}

#[test]
fn a_right_click_on_a_servers_tile_opens_its_menu() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    // The server "Test" has no icon: its tile shows its initial.
    interact(&mut app, |ui| super::right_click(ui, "T"));
    let menu = app.win.menu.as_ref().expect("the server's menu");
    assert_eq!(menu.place.as_deref(), Some(SERVER));
    assert!(labels(&app).contains(&"Leave server".to_owned()));
}

#[test]
fn a_servers_menu_shows_and_changes_its_notifications() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(100.0, 100.0), false);
    // Its sections folded at first; Edit server profile, alone in its
    // section, shows itself.
    assert_eq!(
        labels(&app),
        [
            "Mark as read",
            "Notifications",
            "Edit server profile",
            "More",
            "Leave server",
        ]
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(1)));
    assert!(app.win.menu.is_some(), "a header keeps the menu open");
    assert_eq!(
        labels(&app),
        [
            "Mark as read",
            "Notifications",
            "Mute server",
            "Notification settings",
            "Hide muted channels",
            "Privacy Settings",
            "Edit server profile",
            "More",
            "Leave server",
        ]
    );
    let shown = rows(&app);
    assert_eq!(shown[1].2, Check::Fold(true));
    assert_eq!(shown[3].1, "Only @mentions", "the server's default");
    assert_eq!(shown[4].2, Check::Box(true));
    assert_eq!(submenu(&app, "Mute server").len(), MUTE_TIMES.len());
    assert_eq!(
        submenu(&app, "Notification settings"),
        [
            ("All messages".into(), Check::None),
            ("@mentions + Unreads".into(), Check::None),
            ("Only @mentions".into(), Check::Current),
            ("Nothing".into(), Check::None),
            ("Suppress @everyone and @here".into(), Check::Box(false)),
            ("Suppress all role @mentions".into(), Check::Box(true)),
            ("Suppress Highlights".into(), Check::Box(false)),
            ("Mute New Events".into(), Check::Box(false)),
            ("Mobile Push Notifications".into(), Check::Box(true)),
        ]
    );

    // Clicked itself, Mute server mutes until it's turned back on.
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(2)));
    assert!(app.win.menu.is_none());
    assert_eq!(
        changes(&mut app),
        [(SERVER.into(), NotificationChange::Mute(Muting::Always))]
    );

    // Opened again, Notifications is open as it was left. Its times are
    // its submenu's, which the pointer opens.
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(100.0, 100.0), false);
    assert_eq!(index(&app, "Mute server"), 2, "still unfolded");
    let _ = app.update(Message::Menu(crate::menus::Event::Light(2)));
    interact(&mut app, |ui| {
        ui.click("For 1 hour").expect("the time");
    });
    assert_eq!(
        changes(&mut app),
        [(SERVER.into(), NotificationChange::Mute(Muting::Minutes(60)))]
    );

    // A level, then a switch, which turns over and keeps the menu open, as
    // Hide muted channels does in the menu itself. The pointer opens the
    // submenu.
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let _ = app.update(Message::Menu(crate::menus::Event::Light(3)));
    assert_eq!(app.win.menu.as_ref().and_then(|menu| menu.sub), Some(3));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(5)));
    assert_eq!(
        submenu(&app, "Notification settings")[5].1,
        Check::Box(false)
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(4)));
    assert_eq!(rows(&app)[4].2, Check::Box(false));
    let _ = app.update(Message::Menu(crate::menus::Event::Light(3)));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(3)));
    assert!(app.win.menu.is_none());
    assert_eq!(
        changes(&mut app),
        [
            (SERVER.into(), NotificationChange::SuppressRoles(false)),
            (SERVER.into(), NotificationChange::HideMuted(false)),
            (
                SERVER.into(),
                NotificationChange::Level(Some(NotifyLevel::Nothing))
            ),
        ]
    );

    // The header's dropdown has the same rows, in Discord's order.
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(100.0, 100.0), true);
    assert_eq!(
        labels(&app),
        [
            "Notification settings",
            "Privacy Settings",
            "Edit server profile",
            "Hide muted channels",
            "Leave server",
            "My Permissions"
        ]
    );

    // Its Privacy Settings, ticked as the account's settings say; a box
    // turned over changes them for the server.
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    assert_eq!(
        submenu(&app, "Privacy Settings"),
        [
            ("Direct Messages".into(), Check::Box(true)),
            ("Activity Status".into(), Check::Box(true)),
            ("Activity Joining".into(), Check::Box(true)),
        ]
    );
    let privacy = index(&app, "Privacy Settings");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(privacy)));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(0)));
    let sent: Vec<_> = std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Privacy(change)) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        [backcord_core::chat::PrivacyChange::DmsIn {
            server: "10".into(),
            allowed: false
        }]
    );
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    assert_eq!(
        submenu(&app, "Privacy Settings")[0],
        ("Direct Messages".into(), Check::Box(false)),
        "it shows at once"
    );
}

/// A switch of the servers' notifications turned over and back in the menu,
/// which stays open, sends the one it shows both times.
#[test]
fn a_servers_notification_switches_turn_back_in_the_same_menu() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let at = index(&app, "Notification settings");
    let _ = app.update(Message::Menu(crate::menus::Event::Light(at)));
    // Suppress Highlights, Mute New Events, Mobile Push Notifications.
    for row in [6, 7, 8] {
        let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(row)));
        let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(row)));
    }
    let sent: Vec<_> = changes(&mut app)
        .into_iter()
        .map(|(_, change)| change)
        .collect();
    assert_eq!(
        sent,
        [
            NotificationChange::SuppressHighlights(true),
            NotificationChange::SuppressHighlights(false),
            NotificationChange::MuteEvents(true),
            NotificationChange::MuteEvents(false),
            NotificationChange::MobilePush(false),
            NotificationChange::MobilePush(true),
        ]
    );
}

#[test]
fn notification_settings_open_from_the_servers_menu_as_a_dialog() {
    use backcord_core::backcord_discord::notifications::{Level, Override};
    // Talk has a level of its own.
    let (mut app, _folder) = discord_server(0, |_, marks| {
        std::sync::Arc::make_mut(&mut marks.notifications)
            .overrides
            .insert(
                "4".into(),
                Override {
                    level: Some(Level::All),
                    ..Default::default()
                },
            );
    });
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let at = index(&app, "Notification settings");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert!(app.win.menu.is_none());
    assert_eq!(
        app.client.state().notification_settings.as_deref(),
        Some(SERVER)
    );
    for words in [
        "Notification Settings",
        "@mentions + Unreads",
        "Suppress Highlights",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // The rest scrolls into view, with Talk's override.
    for words in [
        "Mute New Events",
        "Mobile Push Notifications",
        "NOTIFICATION OVERRIDES",
        "Select a channel or category",
        "Channel or Category",
        "Mentions + Unreads",
        "TALK",
        "2 channels",
    ] {
        assert!(super::present(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("@mentions + Unreads").expect("the level");
    });
    assert_eq!(
        changes(&mut app),
        [(
            SERVER.into(),
            NotificationChange::Level(Some(NotifyLevel::Hybrid))
        )]
    );
    // A channel added takes the level it follows as its own; one taken
    // off has its own cleared.
    let _ = app.update(Message::ServerDialog(
        crate::server_dialogs::Event::NotifyAdd(GENERAL.into()),
    ));
    let _ = app.update(Message::ServerDialog(crate::server_dialogs::Event::Notify(
        TALK.into(),
        NotificationChange::Clear,
    )));
    assert_eq!(
        changes(&mut app),
        [
            (
                GENERAL.into(),
                NotificationChange::Level(Some(NotifyLevel::All))
            ),
            (TALK.into(), NotificationChange::Clear),
        ]
    );
    key(&mut app, key::Named::Escape);
    assert!(app.client.state().notification_settings.is_none());
}

#[test]
fn the_bell_and_a_channels_menu_offer_the_same_notification_choices() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    let _ = app.sync();
    assert_eq!(app.client.state().selected.as_deref(), Some(GENERAL));
    assert!(app.client.app.notifications(GENERAL).is_some());
    let _ = app.update(Message::Bell);
    let row = |label: &str, subtitle: &str, check| (label.into(), subtitle.into(), check);
    assert_eq!(
        rows(&app),
        [
            row("Mute channel", "", Check::None),
            row("Use category default", "Only @mentions", Check::Current),
            row("All messages", "", Check::None),
            row("@mentions + Unreads", "", Check::None),
            row("Only @mentions", "", Check::None),
            row("Nothing", "", Check::None),
        ]
    );
    assert_eq!(submenu(&app, "Mute channel").len(), MUTE_TIMES.len());
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(4)));
    assert_eq!(
        changes(&mut app),
        [(
            GENERAL.into(),
            NotificationChange::Level(Some(NotifyLevel::Mentions))
        )]
    );

    // Its own menu has the same, the levels in a submenu.
    open_place(&mut app, GENERAL, Point::new(100.0, 100.0), false);
    let at = index(&app, "Notification settings");
    assert_eq!(rows(&app)[at].1, "Only @mentions");
    assert_eq!(submenu(&app, "Notification settings").len(), 5);
    assert!(labels(&app).contains(&"Mute channel".to_owned()));

    // A category's says what it is.
    let _ = crate::place_menus::open_place_menu(&mut app, TALK, Point::new(100.0, 100.0), false);
    assert_eq!(
        labels(&app),
        [
            "Mark as read",
            "Collapse All Categories",
            "Mute category",
            "Notification settings",
            "My Permissions"
        ]
    );
    assert_eq!(rows(&app)[3].1, "Only @mentions");
}

#[test]
fn a_submenu_opens_beside_its_row_and_follows_the_keys() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let _ = app.update(Message::Menu(crate::menus::Event::Light(3)));
    let row = bounds(&app, "Notification settings");
    let first = bounds(&app, "All messages");
    assert!(first.x > row.x + row.width, "to the right of the menu");
    assert!(
        (first.y - row.y).abs() < 2.0,
        "its first row level with the row: {first:?} {row:?}"
    );
    // The pointer onto another row closes it.
    let _ = app.update(Message::Menu(crate::menus::Event::Light(6)));
    assert_eq!(app.win.menu.as_ref().and_then(|menu| menu.sub), None);

    // In a window too short for it the menu scrolls, and says how far...
    let frame = app.shell.frame;
    app.shell.frame = iced::Size::new(frame.width, 200.0);
    app.window = app.shell.frame;
    open_place(&mut app, SERVER, Point::new(100.0, 20.0), false);
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.point_at(Point::new(150.0, 100.0));
    ui.simulate(crate::widgets::swipe(-40.0));
    let scrolled: Vec<f32> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::Menu(crate::menus::Event::Scrolled(down)) => Some(down),
            _ => None,
        })
        .collect();
    assert_eq!(scrolled.last(), Some(&40.0), "{scrolled:?}");
    app.shell.frame = frame;
    app.window = frame;
    // ...and a submenu opens beside its row where the row shows, that
    // far up from its unscrolled place.
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let _ = app.update(Message::Menu(crate::menus::Event::Light(3)));
    let unscrolled = bounds(&app, "All messages");
    let _ = app.update(Message::Menu(crate::menus::Event::Scrolled(40.0)));
    let first = bounds(&app, "All messages");
    assert!((unscrolled.y - 40.0 - first.y).abs() < 1.0, "{first:?}");

    // Without room on the right, it opens on the left.
    let right = app.window.width - 10.0;
    open_place(&mut app, SERVER, Point::new(right, 100.0), false);
    let _ = app.update(Message::Menu(crate::menus::Event::Light(3)));
    let row = bounds(&app, "Notification settings");
    let first = bounds(&app, "All messages");
    assert!(first.x + first.width < row.x, "{first:?} {row:?}");

    // Right opens the lit row's, its first row lit; the arrows move in it,
    // Left leaves it and Escape closes the menu.
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    // Past Mark as read and the Notifications header, Mute server.
    for _ in 0..3 {
        key(&mut app, key::Named::ArrowDown);
    }
    key(&mut app, key::Named::ArrowRight);
    let menu = app.win.menu.as_ref().expect("open");
    assert_eq!((menu.sub, menu.sub_lit), (Some(2), Some(0)));
    key(&mut app, key::Named::ArrowDown);
    assert_eq!(app.win.menu.as_ref().and_then(|menu| menu.sub_lit), Some(1));
    key(&mut app, key::Named::ArrowLeft);
    let menu = app.win.menu.as_ref().expect("open");
    assert_eq!((menu.sub, menu.lit), (None, Some(2)));
    key(&mut app, key::Named::ArrowRight);
    key(&mut app, key::Named::Enter);
    assert!(app.win.menu.is_none());
    assert_eq!(
        changes(&mut app),
        [(SERVER.into(), NotificationChange::Mute(Muting::Minutes(15)))]
    );
}

/// Mute All Servers goes as one paced job, not a request for each at once.
#[test]
fn muting_all_servers_goes_paced() {
    let (mut app, _folder) = super::preview();
    let mut core = member_server(&["30"]);
    with_clubs(&mut core);
    app.client.app = core;
    let _ = app.sync();
    app.client.sent.clear();
    let mute = backcord_core::application::MenuChoice::MuteAllServers;
    let _ = crate::place_menus::choose_place(&mut app, SERVER.into(), mute);
    let jobs: Vec<usize> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Paced { steps, .. }) => Some(steps.len()),
            _ => None,
        })
        .collect();
    assert_eq!(jobs, [3]);
    assert!(changes(&mut app).is_empty(), "none on its own");
}

#[test]
fn a_members_roles_tick_in_place_and_invite_to_server_lists_the_servers() {
    let (mut app, _folder) = super::preview();
    let mut core = member_server(&["30"]);
    with_clubs(&mut core);
    app.client.app = core;
    let _ = app.sync();
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "4",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    crate::menu_folds::unfold_all(&mut app);
    // Roles: those this account may give or take, ticked where held.
    assert_eq!(
        submenu(&app, "Roles"),
        [
            ("Crew".into(), Check::Box(true)),
            ("Wardens".into(), Check::Box(false)),
        ]
    );
    assert_eq!(
        submenu(&app, "Invite to server"),
        [("Club".into(), Check::None)],
        "not the server she's shown in, nor one that doesn't let Alice invite"
    );
    let roles = index(&app, "Roles");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(roles)));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(0)));
    assert_eq!(
        submenu(&app, "Roles")[0].1,
        Check::Box(false),
        "Crew unticks at once, and the menu stays open"
    );
}

/// Someone's Roles, from under their voice channel, are its server's
/// whatever is open: with a DM open, or nothing, the row was greyed.
#[test]
fn a_voice_members_roles_are_their_servers_with_no_channel_of_it_open() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    let _ = app.sync();
    app.client.app.state.selected = None;
    let _ = crate::call::update(
        &mut app,
        crate::call::Event::Person("discord:10:12".into(), "4".into(), Point::new(300.0, 200.0)),
    );
    crate::menu_folds::unfold_all(&mut app);
    assert_eq!(
        submenu(&app, "Roles"),
        [
            ("Crew".into(), Check::Box(true)),
            ("Wardens".into(), Check::Box(false)),
        ]
    );
}

/// The command palette offers those of the server and the channel open, and
/// asks first as their menus do.
#[test]
fn the_command_palette_asks_first_as_the_menus_do() {
    use crate::palette::{Run, commands, run};
    use backcord_core::application::MenuChoice;
    let (mut app, _folder) = discord_server(
        backcord_core::backcord_discord::ready::permission::MANAGE_CHANNELS,
        |_, _| {},
    );
    app.client.gone = true;
    app.client.app.state.navigation =
        backcord_core::application::Navigation::Server(SERVER.to_owned());
    app.client.app.state.selected = Some(GENERAL.to_owned());
    let of = |app: &App, place: &str, wanted: MenuChoice| {
        let found = commands(app).into_iter().find(|command| {
            matches!(&command.run, Run::Place(id, choice) if id == place && *choice == wanted)
        });
        found.expect("offered").run
    };
    let delete = of(&app, GENERAL, MenuChoice::DeleteChannel);
    let _ = run(&mut app, delete);
    assert!(app.client.state().channel_dialog.is_some(), "it asks");
    app.client.app.state.channel_dialog = None;
    let leave = of(&app, SERVER, MenuChoice::LeaveServer);
    let _ = run(&mut app, leave);
    assert!(app.client.state().leave.is_some(), "Leave server asks");
}

#[test]
fn a_channels_management_choices_ask_first() {
    let (mut app, _folder) = discord_server(
        backcord_core::backcord_discord::ready::permission::MANAGE_CHANNELS
            | backcord_core::backcord_discord::ready::permission::CREATE_INSTANT_INVITE,
        |_, _| {},
    );
    app.client.gone = true;
    open_place(&mut app, GENERAL, Point::new(100.0, 100.0), false);
    let delete = index(&app, "Delete channel");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(delete)));
    assert!(app.client.state().channel_dialog.is_some(), "it asks");
    app.client.app.state.channel_dialog = None;

    open_place(&mut app, GENERAL, Point::new(100.0, 100.0), false);
    let invite = index(&app, "Invite to channel");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(invite)));
    assert!(app.client.state().invite.is_some(), "the invite's dialog");

    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let leave = index(&app, "Leave server");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(leave)));
    assert!(app.client.state().leave.is_some(), "Leave server asks");
    app.client.app.state.leave = None;

    // Cancella tutto asks too; while it goes on, the menu stops it.
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let delete_all = index(&app, "Delete all");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(delete_all)));
    assert!(app.client.state().delete_all.is_some(), "Delete all asks");
    let _ = app.update(Message::ServerDialog(
        crate::server_dialogs::Event::DeleteAll,
    ));
    assert!(app.client.state().delete_all.is_none());
    // No backend here takes it, so it ends at once rather than wait for
    // word that can't come.
    assert!(app.client.state().deleting_all(SERVER).is_none());
    app.client
        .app
        .state
        .deleting_all
        .push(backcord_core::application::DeletingAll {
            place: SERVER.to_owned(),
            name: "Server".to_owned(),
            deleted: 0,
            stopping: false,
        });
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    assert!(labels(&app).contains(&"Stop deleting".to_owned()));
    assert!(!labels(&app).contains(&"Delete all".to_owned()));
}

#[test]
fn a_servers_top_shows_its_boost_goal_and_events_as_discords_does() {
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.banner = Some("https://cdn.example/banner.png".into());
        server.boost_bar = true;
        server.boosts = 7;
        server.events = std::sync::Arc::new(ready::scheduled_events(&serde_json::json!([
            {"id": "1", "name": "Movie night", "status": 2,
             "description": "Bring **snacks**",
             "scheduled_start_time": "2026-11-14T20:00:00+00:00",
             "entity_metadata": {"location": "Lounge"}},
            {"id": "2", "name": "Over", "status": 3,
             "scheduled_start_time": "2026-11-01T20:00:00+00:00"},
        ])));
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    assert!(shows(&app, "Boost Goal") && shows(&app, "7/14 Boosts"));
    assert!(shows(&app, "1 Event") && !shows(&app, "Server Boosts"));
    interact(&mut app, |ui| {
        ui.click("1 Event").expect("the events row");
    });
    // The row opens the Events dialog, with each event's card.
    assert!(app.client.state().events_dialog.is_some());
    for words in [
        "Movie night",
        "Happening now",
        "Bring snacks",
        "Lounge",
        "Interested",
        "Share",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Create Event"), "a plain member makes none");
}

#[test]
fn a_recurring_events_interest_asks_which_events_and_a_leaving_host_whether_to_end_it() {
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.events = std::sync::Arc::new(ready::scheduled_events(&serde_json::json!([
            {"id": "1", "name": "Movie night", "status": 1,
             "scheduled_start_time": "2030-11-14T20:00:00+00:00",
             "entity_metadata": {"location": "Lounge"},
             "recurrence_rule": {"frequency": 2, "interval": 1, "by_weekday": [3]}},
        ])));
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("1 Event").expect("the events row");
    });
    interact(&mut app, |ui| {
        ui.click("Interested").expect("the Interested button");
    });
    for words in [
        "I am interested in...",
        "Only this event",
        "All events in this series",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("the picker's Cancel");
    });
    assert!(shows(&app, "Movie night") && !shows(&app, "Only this event"));
    app.client.dispatch(Action::Events(
        backcord_core::application::EventsAction::Close,
    ));
    // A host leaving their event under way is asked, as on Discord.
    app.client.app.state.end_event = Some(backcord_core::application::EndEventAsk {
        server: SERVER.into(),
        event: "1".into(),
    });
    let _ = app.sync();
    for words in [
        "Do you want to also end the event?",
        "No, just disconnect",
        "Yes, end the event",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("No, just disconnect").expect("the answer");
    });
    assert!(app.client.state().end_event.is_none());
}

#[test]
fn a_recurring_events_card_offers_its_series_calendar_and_ids() {
    use backcord_core::backcord_discord::ready::permission;
    let (mut app, _folder) = discord_server(
        permission::MANAGE_EVENTS | permission::CREATE_EVENTS,
        |server, _| {
            server.events = std::sync::Arc::new(ready::scheduled_events(&serde_json::json!([
                {"id": "1", "name": "Movie night", "status": 1,
                 "scheduled_start_time": "2030-11-14T20:00:00+00:00",
                 "entity_type": 3, "entity_metadata": {"location": "Lounge"},
                 "recurrence_rule": {"frequency": 2, "interval": 1, "by_weekday": [3]}},
            ])));
        },
    );
    app.layout.developer_mode = true;
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("1 Event").expect("the events row");
    });
    for words in [
        "Add to Calendar",
        "Events in series",
        "Copy Event ID",
        "Copy Recurrence ID",
        "Edit this Event",
        "Edit all Events in this Series",
        "Cancel this Event",
        "Cancel all Events in this Series",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Add to Calendar").expect("Add to Calendar");
    });
    for words in [
        "Add to Google Calendar",
        "Add to Yahoo",
        "Download ICS file",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Cancel this Event").expect("Cancel this Event");
    });
    assert!(shows(&app, "Are you sure you want to cancel this event?"));
    // Never Mind goes to the series it's one of.
    interact(&mut app, |ui| {
        ui.click("Never Mind").expect("Never Mind");
    });
    assert!(shows(&app, "EVENTS IN SERIES") && !shows(&app, "Restore Event"));
    app.client.dispatch(Action::Events(
        backcord_core::application::EventsAction::New,
    ));
    let _ = app.sync();
    for words in [
        "Location",
        "Event Info",
        "Review",
        "So no one gets lost on where to go.",
        "Next",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

/// In Italian, whose words are longer, each occurrence's date keeps one whole
/// line in a small window, and its buttons stay inside the dialog.
#[test]
fn a_series_dates_stay_whole_beside_italian_buttons() {
    use backcord_core::{application::EventsAction, backcord_discord::ready::permission};
    super::install_fonts();
    let _italian = backcord_iced_kit::i18n::italian_here();
    let (mut app, _folder) = discord_server(
        permission::MANAGE_EVENTS | permission::CREATE_EVENTS,
        |server, _| {
            server.events = std::sync::Arc::new(ready::scheduled_events(&serde_json::json!([
                {"id": "1", "name": "Movie night", "status": 1,
                 "scheduled_start_time": "2030-11-14T20:00:00+00:00",
                 "entity_type": 3, "entity_metadata": {"location": "Lounge"},
                 "recurrence_rule": {"frequency": 2, "interval": 1, "by_weekday": [3]}},
            ])));
        },
    );
    app.shell.frame = iced::Size::new(1000.0, 680.0);
    app.window = app.shell.frame;
    app.layout.developer_mode = true;
    app.client
        .dispatch(Action::Events(EventsAction::Open(SERVER.into())));
    app.client
        .dispatch(Action::Events(EventsAction::Series("1".into())));
    let _ = app.sync();
    let event = app.client.app.server_events(SERVER)[0].clone();
    let first = &backcord_core::application::occurrences(&event, 1)[0];
    let date = backcord_iced_kit::i18n::t(backcord_core::clock::event(
        u64::try_from(first.start).unwrap(),
        first.end.and_then(|end| u64::try_from(end).ok()),
        backcord_core::clock::now_ms() / 1000,
        app.layout.prefs.twelve_hour_clock,
    ));
    interact(&mut app, |ui| {
        let line = ui.find(date.as_str()).expect("the date");
        let line = line.visible_bounds().expect("in view");
        assert!(line.width > 100.0 && line.height < 30.0, "{line:?}");
        for words in [
            "Modifica questo evento",
            "Annulla questo evento",
            "Copia ID ricorrenza",
        ] {
            let button = ui.find(words).unwrap_or_else(|_| panic!("{words}"));
            let button = button.visible_bounds().expect("in view");
            // The dialog is 520 wide, in the window's middle.
            assert!(
                button.x >= 240.0 && button.x + button.width <= 760.0 && button.height < 30.0,
                "{words}: {button:?}"
            );
        }
    });
}

#[test]
fn a_community_without_events_says_so_and_a_server_without_a_bar_shows_none() {
    // Only a member who may create events is offered the row.
    let (mut plain, _plain_folder) = discord_server(0, |server, _| {
        server.community = true;
    });
    plain
        .client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = plain.sync();
    assert!(!shows(&plain, "Events"), "a plain member has no row");
    let (mut app, _folder) = discord_server(
        backcord_core::backcord_discord::ready::permission::CREATE_EVENTS,
        |server, _| {
            server.community = true;
            server.boosts = 7;
        },
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    assert!(!shows(&app, "Boost Goal"), "the bar is off");
    interact(&mut app, |ui| {
        ui.click("Events").expect("the events row");
    });
    assert!(shows(&app, "No upcoming events") || shows(&app, "Loading..."));
    assert!(shows(&app, "Create Event"));
}

/// The keys of the rows over a server's channels.
fn lead(app: &App) -> Vec<String> {
    let rows = &app.sidebar.rows;
    let end = rows
        .iter()
        .position(|row| *row == crate::sidebar::SideRow::LeadEnd)
        .expect("the line over the channels");
    rows[..end]
        .iter()
        .map(crate::sidebar::SideRow::key)
        .collect()
}

#[test]
fn a_servers_top_lists_what_this_account_may_open() {
    use backcord_core::backcord_discord::ready::permission;
    let open = |extra, community, onboarding| {
        let (mut app, folder) = discord_server(extra, |server, _| {
            server.community = community;
            server.onboarding = onboarding;
        });
        app.client
            .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
        let _ = app.sync();
        (app, folder)
    };
    let (plain, _plain_folder) = open(0, false, false);
    let bare = &plain.sidebar.rows;
    assert!(!bare.contains(&crate::sidebar::SideRow::LeadEnd), "nothing");
    let (community, _community_folder) = open(0, true, false);
    assert_eq!(lead(&community), ["lead-space", "browse"]);
    let (mut full, _full_folder) = open(
        permission::BAN_MEMBERS | permission::CREATE_EVENTS,
        true,
        true,
    );
    assert_eq!(
        lead(&full),
        ["lead-space", "events", "channels-roles", "server-members"]
    );
    // The keys reach them as they do the channels.
    let keyed = super::keyed(&full);
    assert!(keyed.iter().any(|(words, ..)| words.starts_with("Members")));
    // Members opens on its page of the server's settings.
    let _ = full.update(Message::Side(crate::sidebar::Event::Members));
    let settings = full.client.state().server_settings.as_ref();
    assert_eq!(
        settings.map(|settings| settings.section),
        Some(backcord_core::chat::SettingsSection::Members)
    );
}

/// A narrow sidebar cuts a label of its top short; wrapped, it ran over
/// the rows beside it.
#[test]
fn a_narrow_sidebar_keeps_its_tops_labels_on_one_line() {
    let may = ready::permission::KICK_MEMBERS | ready::permission::CREATE_EVENTS;
    let (mut app, _folder) = discord_server(may, |server, _| {
        server.community = true;
        server.onboarding = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    let mut tall = |width: f32| {
        app.layout.sidebar_width = Some(width);
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        let mut found = None;
        let _ = ui.find(|candidate: Candidate<'_>| {
            // Cut short, it ends in "…".
            if let Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } = candidate
                && content.starts_with("Channels")
            {
                found = Some(bounds.height);
            }
            None::<()>
        });
        found.expect("its row")
    };
    assert_eq!(tall(180.0), tall(380.0));
}

#[test]
fn the_boost_goal_opens_the_servers_boosts_and_the_preview_has_none() {
    use backcord_core::chat::{
        BoostEvent, BoostWhat, Event, PowerUp, ServerBoosts, SettingsSection,
    };
    let (mut app, _folder) = discord_server(ready::permission::MANAGE_GUILD, |server, _| {
        server.boost_bar = true;
        server.boosts = 31;
        server.premium_tier = 3;
        server.guild_tags = true;
    });
    app.shell.frame = iced::Size::new(1600.0, 2400.0);
    crate::window_bar::fit_window(&mut app);
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    assert!(shows(&app, "31 Boosts"), "no goal is left");
    interact(&mut app, |ui| {
        ui.click("Boost Goal").expect("the bar");
    });
    let page = |app: &App| app.client.state().boosts_page.clone();
    assert!(page(&app).is_some_and(|page| page.loading));
    assert!(shows(&app, "Levels") && shows(&app, "Loading..."));
    let line = |name: &str, what| BoostEvent {
        user: "7".into(),
        name: name.into(),
        color: None,
        gradient: None,
        what,
        at: 1_797_000_000,
    };
    app.client.apply(Event::ServerBoosts {
        server: SERVER.into(),
        result: Ok(ServerBoosts {
            refused: None,
            read: 0,
            power_ups: vec![PowerUp {
                id: "9".into(),
                server: SERVER.into(),
                name: Some("Server Tag".into()),
                ends: backcord_core::clock::now_ms() + 5 * 86_400_000 + 3_600_000,
            }],
            spent: Some(20),
            features: vec!["GUILD_TAGS".into()],
            activity: vec![
                line("Ann", BoostWhat::Gave),
                line("Ben", BoostWhat::Expired),
            ],
        }),
    });
    let _ = app.sync();
    for words in [
        "Level 3",
        "Game Servers",
        "11",
        "20",
        "31",
        "Boost This Server",
        "How do Boosts work?",
        "Ann",
        "gave 1 boost.",
        "1 boost expired.",
        "Power-ups with an end date",
        "Of other people's Boosts Discord says only since when, and an end once it's set.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // The perks' pictures have room for their words, which spill out of none.
    let wide = |app: &App, words: &str| {
        let mut wide = 0.0;
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Text {
                content, bounds, ..
            } = candidate
                && content == words
            {
                wide = bounds.width;
            }
            None::<()>
        });
        wide
    };
    for words in ["BACK", "GGEZ"] {
        assert!(wide(&app, words) > wide(&app, "CORD") * 0.8, "{words}");
    }
    let boosts = |event| Message::Boosts(event);
    let _ = app.update(boosts(crate::boosts_page::Event::PutAway));
    assert!(!shows(&app, "How do Boosts work?"), "put away");
    // A perk's page of the server's settings, then the account's boosts.
    let _ = app.update(boosts(crate::boosts_page::Event::Configure(
        SettingsSection::ServerTag,
    )));
    let section = |app: &App| {
        let settings = app.client.state().server_settings.as_ref();
        settings.map(|settings| settings.section)
    };
    assert_eq!(section(&app), Some(SettingsSection::ServerTag));
    app.client.dispatch(Action::CloseServerSettings);
    let _ = app.update(boosts(crate::boosts_page::Event::Give));
    assert_eq!(
        app.win.settings_section,
        crate::settings::Section::ServerBoost
    );
    // A channel takes the page's place.
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    assert!(page(&app).is_none());
    let (preview, _preview_folder) = preview();
    assert!(!shows(&preview, "Boost Goal"));
}

#[test]
fn a_moving_banner_plays_for_as_long_as_its_server_shows() {
    let still = "https://cdn.example/banners/10/a_77.webp?size=600";
    let (mut app, _folder) = discord_server(0, |server, _| {
        server.banner = Some(still.into());
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let _ = app.sync();
    let moving = backcord_core::chat::moving_banner(still).expect("it moves");
    let picture = super::animated_emoji();
    let at = picture.clone();
    super::change(&mut app, move |state| {
        state.pictures.insert(moving, at);
    });
    // With nothing under the pointer, and long after it opened.
    app.pointed.side = None;
    app.sidebar.opened -= std::time::Duration::from_secs(60);
    super::redraw(&app);
    let address = std::sync::Arc::as_ptr(&picture) as usize;
    let keys = app.win.pictures.players.keys();
    assert!(keys.iter().any(|key| key.0 == address));
}

#[test]
fn the_window_size_follows_a_resize() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    // As it opens, then resized smaller than it lays out in.
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(
        app.shell.frame,
    )));
    let size = iced::Size::new(700.0, 500.0);
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(size)));
    assert_eq!(app.window, size);
}

#[test]
fn a_messages_menu_takes_its_apps_in_place_once_they_come() {
    use backcord_core::chat::{ChatMessage, CommandIndex, Event};
    use std::sync::Arc;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    assert_eq!(app.client.state().selected.as_deref(), Some(GENERAL));
    let said = |item: &str, body: &str| {
        Arc::new(ChatMessage {
            item: item.into(),
            author: "Sam".into(),
            body: body.into(),
            timestamp: 1,
            can_react: true,
            can_reply: true,
            ..Default::default()
        })
    };
    super::change(&mut app, |state| {
        state.messages = Arc::new(vec![said("m0", "first"), said("m1", "second")]);
    });
    let _ = crate::menus::open_menu(&mut app, 1, Point::new(400.0, 300.0));
    assert_eq!(
        app.win.menu.as_ref().and_then(|menu| menu.item.as_deref()),
        Some("m1")
    );
    let before = rows(&app);
    assert!(
        !before.iter().any(|(label, ..)| label == "Apps"),
        "no index yet"
    );

    let _ = crate::menus::menu_light(&mut app, 0);
    // Earlier history comes in above while the menu is open, then the
    // room's commands.
    super::change(&mut app, |state| {
        let mut messages = vec![said("m-1", "earlier")];
        messages.extend(state.messages.iter().cloned());
        state.messages = Arc::new(messages);
    });
    let notes = CommandIndex::parse(
        &serde_json::json!({
            "applications": [{"id": "8", "name": "Notes", "flags": "0"}],
            "application_commands": [
                {"id": "4", "type": 3, "application_id": "8", "name": "Save note",
                 "description": "", "integration_types": [1], "contexts": [0, 1, 2],
                 "version": "1"}],
        }),
        true,
    );
    app.client.apply(Event::CommandIndex {
        room: GENERAL.into(),
        index: Ok(Arc::new(notes)),
    });
    let _ = app.sync();
    let menu = app.win.menu.as_ref().expect("still open");
    assert_eq!(menu.item.as_deref(), Some("m1"), "the same message's");
    assert_eq!(menu.lit, Some(0), "its light kept");
    let after = rows(&app);
    assert_eq!(after.len(), before.len() + 1);
    let apps = after
        .iter()
        .position(|(label, ..)| label == "Apps")
        .expect("Apps");
    assert_eq!(menu.rows[apps].submenu[0].label, "Save note");
    // Once in, it isn't built again on the next batch.
    let _ = crate::menus::menu_light(&mut app, apps);
    let _ = app.sync();
    assert_eq!(app.win.menu.as_ref().expect("open").sub, Some(apps));
}

/// Remind Me in a message's menu offers Discord's times and sets one;
/// then the menu offers Edit Reminder and Remove Reminder.
#[test]
fn a_messages_menu_sets_and_removes_a_reminder() {
    use backcord_core::chat::ChatMessage;
    use std::sync::Arc;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    super::change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "d:100".into(),
            author: "Sam".into(),
            body: "the setlist".into(),
            timestamp: 1,
            can_react: true,
            can_reply: true,
            ..Default::default()
        })]);
    });
    let open = |app: &mut App| {
        let _ = crate::menus::open_menu(app, 0, Point::new(400.0, 300.0));
        crate::menu_folds::unfold_all(app);
    };
    open(&mut app);
    assert!(!labels(&app).contains(&"Edit Reminder".to_owned()));
    let times: Vec<String> = submenu(&app, "Remind Me")
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(
        times,
        [
            "in 30m",
            "in 1h",
            "in 4h",
            "Tomorrow at 9:00am",
            "Monday at 9:00am",
            "Custom..."
        ]
    );
    let now = backcord_core::clock::now_ms();
    let _ = app.update(Message::Menu(crate::menus::Event::Light(index(
        &app,
        "Remind Me",
    ))));
    let _ = app.update(Message::Menu(crate::menus::Event::SubChoose(1)));
    let due = app
        .client
        .state()
        .reminder("d:100")
        .and_then(|reminder| reminder.due_at)
        .expect("a reminder");
    assert!(due >= now + 3_600_000 && due < now + 3_700_000, "{due}");

    open(&mut app);
    assert!(labels(&app).contains(&"Edit Reminder".to_owned()));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(index(
        &app,
        "Remove Reminder",
    ))));
    assert!(app.client.state().reminder("d:100").is_none());
}

#[test]
fn a_menus_keys_pass_over_greyed_rows_and_clicks_on_them_do_nothing() {
    use crate::menus::{Menu, MenuAct, MenuRow};
    use backcord_core::application::MenuChoice;
    let (mut app, _folder) = preview();
    let row = |choice, disabled| MenuRow {
        disabled,
        ..MenuRow::new(MenuAct::Place(choice), "row", crate::pictures::Icon::Id)
    };
    app.win.menu = Some(Menu {
        place: Some("nowhere".into()),
        ..Menu::new(
            Point::new(200.0, 120.0),
            vec![
                row(MenuChoice::MarkRead, false),
                row(MenuChoice::AddFriend, true),
                row(MenuChoice::OpenChat, false),
                row(MenuChoice::AcceptFriend, true),
            ],
        )
    });
    let down = || {
        Message::Key(
            keyboard::Key::Named(key::Named::ArrowDown),
            keyboard::Modifiers::default(),
        )
    };
    let mut lit = Vec::new();
    for _ in 0..4 {
        let _ = app.update(down());
        lit.push(app.win.menu.as_ref().expect("the menu stays").lit);
    }
    assert_eq!(lit, [Some(0), Some(2), Some(0), Some(2)]);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(1)));
    assert!(app.win.menu.is_some(), "a greyed row keeps the menu open");
}

/// A right click on someone's mention in a message opens their menu, with
/// their moderation (Time out, Kick, Ban) where this account may.
#[test]
fn a_right_click_on_a_mention_opens_the_persons_menu() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:11".into());
    let _ = app.sync();
    app.timeline.pressed_link = Some(("backcord:user/6".into(), app.pressed.get()));
    let _ = app.update(Message::Timeline(crate::timeline::Event::RowMenu(
        "any".into(),
        Point::new(300.0, 200.0),
    )));
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("a menu");
    assert_eq!(menu.place.as_deref(), Some("6"));
    let shown = rows(&app);
    // The member's moderation as from their name; this server's roles give
    // kicking and banning.
    assert!(
        shown.iter().any(|row| row.0.starts_with("Kick")),
        "{shown:?}"
    );
}

/// Ctrl and a click pick several in the member list, lit as selected; a
/// right click on one of them opens the menu of them all, without what's
/// about one person, and its Kick asks once and kicks each.
#[test]
fn ctrl_picks_several_whose_menu_kicks_them_all() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:11".into());
    let _ = app.sync();
    app.modifiers = iced::keyboard::Modifiers::CTRL;
    for user in ["4", "6"] {
        let _ = app.update(Message::Members(crate::members::Event::Open(user.into())));
    }
    assert_eq!(app.client.state().picked.len(), 2);
    assert!(app.profiles.card.is_none(), "picking opens no card");
    app.modifiers = iced::keyboard::Modifiers::empty();
    let _ = app.update(Message::PersonMenu("6".into(), Point::new(300.0, 200.0)));
    let shown = rows(&app);
    assert_eq!(shown[0].0, "2 people picked");
    assert!(shown.iter().any(|row| row.0 == "Ban"));
    assert!(
        !shown
            .iter()
            .any(|row| row.0 == "Profile" || row.0 == "Roles")
    );
    let kick = index(&app, "Kick");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(kick)));
    let dialog = app
        .client
        .state()
        .person_dialog
        .clone()
        .expect("the dialog");
    assert_eq!(dialog.others, ["6"]);
    let _ = std::mem::take(&mut app.client.sent);
    let _ = app.update(Message::Person(crate::person_menu::Event::Answer));
    let kicked: Vec<String> = std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Member {
                user,
                change: backcord_core::chat::MemberChange::Kick { .. },
                ..
            }) => Some(user),
            _ => None,
        })
        .collect();
    assert_eq!(kicked, ["4", "6"]);
    // A right click on someone not picked ends the picking.
    let _ = app.update(Message::PersonMenu("3".into(), Point::new(300.0, 200.0)));
    assert!(app.client.state().picked.is_empty());
}

/// The member list's menu opened on `user` with the Lounge's chat open,
/// where Dave, server muted, and Alice are in the call.
fn lounge_member_menu(user: &str) -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:12".into());
    let _ = app.sync();
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        user,
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    crate::menu_folds::unfold_all(&mut app);
    (app, folder)
}

#[test]
fn a_members_menu_beside_a_voice_channel_ticks_and_changes_the_calls_rows() {
    let (mut app, _folder) = lounge_member_menu("4");
    let shown = rows(&app);
    let row = |label: &str| {
        shown
            .iter()
            .find(|row| row.0 == label)
            .unwrap_or_else(|| panic!("no {label:?}"))
            .clone()
    };
    assert_eq!(row("Mute").2, Check::Box(false));
    assert_eq!(
        row("Server mute").2,
        Check::Box(true),
        "Dave is server muted"
    );
    assert_eq!(row("Server deafen").2, Check::Box(false));
    let menu = app.win.menu.as_ref().expect("a menu");
    for label in [
        "Mute",
        "Mute Soundboard",
        "Server mute",
        "Server deafen",
        "Disconnect",
    ] {
        let row = menu
            .rows
            .iter()
            .find(|row| row.label == label)
            .expect(label);
        assert!(!row.disabled, "{label} acts");
    }
    let _ = std::mem::take(&mut app.client.sent);
    let server_mute = index(&app, "Server mute");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(server_mute)));
    assert!(app.win.menu.is_some(), "a tick keeps the menu open");
    assert_eq!(rows(&app)[server_mute].2, Check::Box(false));
    let sent = std::mem::take(&mut app.client.sent);
    assert!(
        sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::Member { user, change, .. })
                if user == "4"
                    && *change == backcord_core::chat::MemberChange::ServerMute(false)
        )),
        "unmuted on the server"
    );
    // Clicked again before Discord answers, the row's tick is what goes.
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(server_mute)));
    assert_eq!(rows(&app)[server_mute].2, Check::Box(true));
    let sent = std::mem::take(&mut app.client.sent);
    assert!(
        sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::Member { user, change, .. })
                if user == "4"
                    && *change == backcord_core::chat::MemberChange::ServerMute(true)
        )),
        "muted again, as the box shows"
    );
}

#[test]
fn ones_own_members_menu_opens_the_server_profile_editor() {
    let (mut app, _folder) = lounge_member_menu("1");
    let edit = index(&app, "Edit server profile");
    assert!(!app.win.menu.as_ref().expect("a menu").rows[edit].disabled);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(edit)));
    let editor = app.client.state().profile_editor.as_ref();
    assert!(
        editor.is_some_and(|editor| editor.server.is_some()),
        "the server's profile opens in the editor"
    );
}

#[test]
fn add_note_says_whom_the_note_is_for() {
    let (app, _folder) = lounge_member_menu("4");
    let note = rows(&app)
        .into_iter()
        .find(|row| row.0 == "Add note")
        .expect("Add note");
    assert_eq!(note.1, "Only visible to you");
}

#[test]
fn a_dm_rows_menu_joins_the_call_going_rather_than_starting_one() {
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        Arc::make_mut(riley).capabilities.dm_calls = true;
    });
    let menu = |app: &mut App| {
        let _ = app.update(Message::Side(crate::sidebar::Event::Menu(
            "riley".into(),
            Point::new(300.0, 200.0),
        )));
        let shown = labels(app);
        key(app, key::Named::Escape);
        shown
    };
    let shown = menu(&mut app);
    assert!(shown.contains(&"Start call".to_owned()), "{shown:?}");
    super::change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        Arc::make_mut(riley).people = vec![backcord_core::chat::VoicePerson {
            id: "riley".into(),
            name: "Riley".into(),
            ..Default::default()
        }];
    });
    let shown = menu(&mut app);
    assert!(shown.contains(&"Join call".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"Start call".to_owned()));
}

#[test]
fn shift_and_tab_step_back_through_a_menu() {
    use crate::menus::{Menu, MenuAct, MenuRow};
    use backcord_core::application::MenuChoice;
    let (mut app, _folder) = preview();
    let row = |choice| MenuRow::new(MenuAct::Place(choice), "row", crate::pictures::Icon::Id);
    app.win.menu = Some(Menu {
        place: Some("nowhere".into()),
        ..Menu::new(
            Point::new(200.0, 120.0),
            vec![
                row(MenuChoice::MarkRead),
                row(MenuChoice::AddFriend),
                row(MenuChoice::OpenChat),
            ],
        )
    });
    let tab = |app: &mut App, modifiers: keyboard::Modifiers| {
        app.modifiers = modifiers;
        let _ = app.update(Message::Key(
            keyboard::Key::Named(key::Named::Tab),
            modifiers,
        ));
        app.win.menu.as_ref().expect("the menu stays").lit
    };
    let none = keyboard::Modifiers::default();
    assert_eq!(tab(&mut app, none), Some(0));
    assert_eq!(tab(&mut app, none), Some(1));
    assert_eq!(tab(&mut app, keyboard::Modifiers::SHIFT), Some(0));
    assert_eq!(
        tab(&mut app, keyboard::Modifiers::SHIFT),
        Some(2),
        "round to the last"
    );
}

#[test]
fn every_row_of_a_persons_and_a_places_menu_has_its_icon() {
    let iconless = |app: &App| -> Vec<String> {
        let menu = app.win.menu.as_ref().expect("a menu");
        menu.rows
            .iter()
            .filter(|row| row.icon.is_none())
            .map(|row| row.label.to_string())
            .collect()
    };
    // A member's, from the member list.
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    let _ = app.sync();
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "4",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    assert_eq!(iconless(&app), [""; 0], "a member's");
    // A server's, from its tile and from its name, and a channel's.
    let (mut app, _folder) = discord_server(0, |_, _| {});
    for (place, header) in [(SERVER, false), (SERVER, true), (GENERAL, false)] {
        let at = Point::new(100.0, 100.0);
        let _ = crate::place_menus::open_place_menu(&mut app, place, at, header);
        assert_eq!(iconless(&app), [""; 0], "{place}'s, {header}");
    }
}

/// Follow in someone's menu: ticked while following them, untick to stop.
#[test]
fn follow_in_a_members_menu_ticks_while_following_them() {
    let (mut app, _folder) = lounge_member_menu("4");
    let follow = |app: &App| {
        rows(app)
            .into_iter()
            .find(|row| row.0 == "Follow")
            .map(|row| row.2)
    };
    assert_eq!(follow(&app), Some(Check::Box(false)));
    let at = index(&app, "Follow");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following.as_deref(), Some("4"));
    let reopen = |app: &mut App| {
        let _ = crate::person_menu::open_person_menu(
            app,
            "4",
            Point::new(300.0, 200.0),
            crate::person_menu::CONTEXT_MENU,
        );
        crate::menu_folds::unfold_all(app);
    };
    reopen(&mut app);
    assert_eq!(follow(&app), Some(Check::Box(true)));
    let at = index(&app, "Follow");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following, None);
    // Off in Extra Features, menus don't offer it.
    app.layout.prefs.follow_voice = Some(false);
    reopen(&mut app);
    assert_eq!(follow(&app), None);
}

/// Emulate Platforms marks where someone is online beside their name,
/// while it's on.
#[test]
fn emulate_platforms_marks_where_someone_is_online_while_on() {
    use backcord_core::platforms::{Clients, Platform, Status};
    let (mut app, _folder) = super::preview();
    let user = "platforms-window-test";
    backcord_core::platforms::set(
        user,
        Clients::default().with(Platform::Mobile, Status::Idle),
    );
    assert!(app.ctx().platforms(user, 14, 1.0).is_some());
    assert!(app.ctx().platforms("nobody-online", 14, 1.0).is_none());
    app.layout.prefs.show_platforms = Some(false);
    assert!(app.ctx().platforms(user, 14, 1.0).is_none());
}

/// Platform Indicators are on by default, an older BACKCORD's switch that
/// Emulate Platforms shared doesn't hide them, and someone on the desktop
/// app and a phone shows both, in the member list's, a message's and a DM's
/// ids alike.
#[test]
fn platform_indicators_show_desktop_and_mobile_by_default() {
    use backcord_core::platforms::{Clients, Platform, Status};
    let (mut app, _folder) = super::preview();
    // As an older BACKCORD may have saved it, with Emulate Platforms off.
    app.layout.prefs.platform_indicators = Some(false);
    let user = "4242424242";
    backcord_core::platforms::set(
        user,
        Clients::default()
            .with(Platform::Desktop, Status::Online)
            .with(Platform::Mobile, Status::Idle),
    );
    for id in [user, "discord:4242424242", "discord:10:4242424242"] {
        let marks: Vec<_> = crate::looks::platform_marks(&app.layout.prefs, id)
            .iter()
            .collect();
        assert_eq!(
            marks,
            [
                (Platform::Desktop, Status::Online),
                (Platform::Mobile, Status::Idle)
            ],
            "{id}"
        );
        assert!(app.ctx().platforms(id, 14, 1.0).is_some(), "{id}");
    }
    // Emulate Platforms' switch no longer turns them off.
    let _ = app.settings_apply(crate::settings::Event::Pref(
        crate::settings::Pref::EmulatePlatforms(false),
    ));
    assert!(app.ctx().platforms(user, 14, 1.0).is_some());
}

#[test]
fn collapse_all_categories_and_close_all_folders_fold_everything_at_once() {
    use backcord_core::application::MenuChoice;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = crate::place_menus::open_place_menu(
        &mut app,
        "discord:10:4",
        Point::new(100.0, 100.0),
        false,
    );
    crate::menu_folds::unfold_all(&mut app);
    assert!(labels(&app).contains(&"Collapse All Categories".to_owned()));
    let _ = crate::place_menus::choose_place(
        &mut app,
        "discord:10:4".into(),
        MenuChoice::CollapseAllCategories,
    );
    let folded = &app.layout.collapsed["discord:10"];
    assert!(folded.contains("discord:10:4") && folded.contains("discord:10:5"));

    super::change(&mut app, |state| {
        for server in &mut state.servers {
            std::sync::Arc::make_mut(server).folder = Some(backcord_core::chat::ServerFolder {
                id: "discord-folder:7".into(),
                name: Some("Games".into()),
                color: None,
            });
        }
    });
    app.layout.open_folders.insert("discord-folder:7".into());
    let _ = crate::place_menus::open_place_menu(
        &mut app,
        "discord-folder:7",
        Point::new(100.0, 100.0),
        false,
    );
    crate::menu_folds::unfold_all(&mut app);
    assert!(labels(&app).contains(&"Close All Folders".to_owned()));
    let _ = crate::place_menus::choose_place(
        &mut app,
        "discord-folder:7".into(),
        MenuChoice::CloseAllFolders,
    );
    assert!(app.layout.open_folders.is_empty());
}

#[test]
fn a_folders_menu_names_and_colours_it_in_discords_settings() {
    use crate::folder_colour::Event;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    super::change(&mut app, |state| {
        for server in &mut state.servers {
            std::sync::Arc::make_mut(server).folder = Some(backcord_core::chat::ServerFolder {
                id: "discord-folder:7".into(),
                name: Some("Games".into()),
                color: None,
            });
        }
    });
    let _ = crate::place_menus::open_place_menu(
        &mut app,
        "discord-folder:7",
        Point::new(100.0, 100.0),
        false,
    );
    assert!(labels(&app).contains(&"Folder colour".to_owned()));
    let _ = crate::place_menus::choose_place(
        &mut app,
        "discord-folder:7".into(),
        backcord_core::application::MenuChoice::FolderColour,
    );
    let shown = app.folder_colour.as_ref().expect("the dialog");
    assert_eq!((shown.name.as_str(), shown.colour), ("Games", None));
    app.win.menu = None;
    assert!(shows(&app, "Folder name"));
    let _ = app.update(Message::FolderColour(Event::Preset(0x1abc9c)));
    let _ = app.update(Message::FolderColour(Event::Save));
    assert!(app.folder_colour.is_none(), "Save closes it");
    let sent: Vec<_> = std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::SetFolder {
                folder,
                name,
                color,
            }) => Some((folder, name, color)),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [("7".into(), Some("Games".into()), Some(0x1abc9c))]);
}

/// A folded section unfolds and folds with the keys: Right or Enter on
/// its header unfolds it, Left on a row in it folds it again with the
/// header lit; a row inside does what it does.
#[test]
fn a_menus_sections_unfold_and_fold_with_the_keys() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = crate::place_menus::open_place_menu(&mut app, SERVER, Point::new(100.0, 100.0), false);
    assert!(!labels(&app).contains(&"Mute server".to_owned()), "folded");
    key(&mut app, key::Named::ArrowDown);
    key(&mut app, key::Named::ArrowDown);
    key(&mut app, key::Named::ArrowRight);
    assert_eq!(index(&app, "Mute server"), 2, "Right unfolds it");
    key(&mut app, key::Named::ArrowDown);
    key(&mut app, key::Named::ArrowDown);
    key(&mut app, key::Named::ArrowLeft);
    let menu = app.win.menu.as_ref().expect("open");
    assert_eq!(menu.lit, Some(1), "the header lit");
    assert!(
        !labels(&app).contains(&"Mute server".to_owned()),
        "Left folds it"
    );
    key(&mut app, key::Named::Enter);
    assert_eq!(index(&app, "Hide muted channels"), 4, "Enter unfolds it");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(4)));
    assert_eq!(
        changes(&mut app),
        [(SERVER.into(), NotificationChange::HideMuted(false))]
    );
    key(&mut app, key::Named::Escape);
    // More's rows choose as they did.
    open_place(&mut app, SERVER, Point::new(100.0, 100.0), false);
    let delete_all = index(&app, "Delete all");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(delete_all)));
    assert!(app.client.state().delete_all.is_some(), "Delete all asks");
}

/// A message's menu stays flat while short; with a picture's and a link's
/// rows it folds them under Media and Link and its rarer rows under
/// Message, Copy text staying on top; View Reactions, inside Message,
/// opens the reactions once it's unfolded, and Media's Copy Link does what
/// it did.
#[test]
fn a_messages_menu_folds_its_rarer_rows_and_its_pictures() {
    use backcord_core::chat::{Attachment, ChatMessage, Reaction};
    use std::sync::Arc;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.layout.developer_mode = true;
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    super::change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "m0".into(),
            author: "Sam".into(),
            body: "look".into(),
            timestamp: 1,
            can_react: true,
            can_reply: true,
            can_pin: true,
            reactions: vec![Reaction {
                key: "👍".into(),
                count: 1,
                mine: false,
                ..Default::default()
            }],
            attachments: vec![Attachment {
                name: "a.png".into(),
                size: None,
                image: true,
                dimensions: Some((40, 30)),
                preview: None,
                preview_failed: false,
                placeholder: None,
                shown_size: None,
                placement: backcord_core::chat::Placement::Message,
                gif: None,
                spoiler: false,
                video: false,
                url: Some("https://cdn.example.org/a.png".into()),
                description: None,
                ..Default::default()
            }],
            ..Default::default()
        })]);
    });
    // A short menu stays as it is: the message's rows and its picture's.
    let _ = crate::image_viewer::media_menu(&mut app, "m0".into(), 0, false);
    assert!(
        labels(&app).contains(&"Save Image".to_owned()),
        "{:?}",
        labels(&app)
    );
    // A link's rows make it long: Copy text stays on top, the rest folds
    // under Message, Media and Link.
    crate::menus::add_link_rows(&mut app, "https://example.org/");
    let shown = labels(&app);
    assert_eq!(
        shown.first().map(String::as_str),
        Some("Copy text"),
        "{shown:?}"
    );
    for header in ["Message", "Media", "Link"] {
        assert!(shown.contains(&header.to_owned()), "{header}: {shown:?}");
    }
    assert!(!shown.contains(&"View Reactions".to_owned()), "folded");
    assert!(!shown.contains(&"Save Image".to_owned()), "folded");
    let header = index(&app, "Message");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(header)));
    let view = index(&app, "View Reactions");
    assert_eq!(view, header + 1);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(view)));
    assert!(app.win.menu.is_none());
    assert!(
        app.client.state().reactions.is_some(),
        "the reactions' window"
    );

    // Opened again, Message is open as it was left; Media's Copy Link does
    // what it did.
    let _ = crate::image_viewer::media_menu(&mut app, "m0".into(), 0, false);
    crate::menus::add_link_rows(&mut app, "https://example.org/");
    assert_eq!(index(&app, "View Reactions"), index(&app, "Message") + 1);
    let media = index(&app, "Media");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(media)));
    let copy = labels(&app)
        .iter()
        .enumerate()
        .skip(media)
        .find(|(_, label)| *label == "Copy Link")
        .map(|(at, _)| at)
        .expect("Media's Copy Link");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(copy)));
    assert!(app.win.menu.is_none(), "copied, and closed");
}

/// Someone's menu keeps Profile and Message on top and folds the rest:
/// Moderation holds kicking and banning, which asks first once chosen
/// from inside it.
#[test]
fn someones_menu_folds_moderation_and_its_rows_still_ask() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some("discord:10:12".into());
    let _ = app.sync();
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "4",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    let shown = labels(&app);
    assert_eq!(
        shown.first().map(String::as_str),
        Some("Profile"),
        "{shown:?}"
    );
    assert!(shown.contains(&"Moderation".to_owned()), "{shown:?}");
    assert!(
        !shown.iter().any(|label| label.starts_with("Kick")),
        "folded"
    );
    let header = index(&app, "Moderation");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(header)));
    let kick = labels(&app)
        .iter()
        .position(|label| label.starts_with("Kick"))
        .expect("Kick inside");
    assert!(app.win.menu.as_ref().expect("open").rows[kick].inside);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(kick)));
    assert!(
        app.client.state().person_dialog.is_some(),
        "Kick asks first"
    );
    // A name that's also a word of the table's stays a name in Italian.
    if let Some(dialog) = &mut app.client.app.state.person_dialog {
        dialog.name = "magical".into();
    }
    let _italian = backcord_iced_kit::i18n::italian_here();
    // The fixture's window is the sign-in screen: the dialog is drawn alone.
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.window,
        crate::person_menu::view(&app.person, app.ctx()).expect("the question"),
    );
    assert!(ui.find("Espellere magical?").is_ok());
}

#[test]
fn a_full_voice_channel_offers_to_wait_for_a_spot() {
    use backcord_core::application::{MenuChoice, SpotWait};
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let lounge = "discord:10:14";
    let state = &mut app.client.app.state;
    state.discord_online = true;
    let room = state.rooms.iter_mut().find(|room| room.id == lounge);
    let room = std::sync::Arc::make_mut(room.expect("Lounge"));
    room.voice_limit = 1;
    room.people = vec![backcord_core::chat::VoicePerson {
        id: "2".into(),
        ..Default::default()
    }];
    let name = room.name.clone();
    // The menu offers both ways of waiting.
    open_place(&mut app, lounge, Point::new(80.0, 120.0), false);
    let offered = labels(&app);
    assert!(offered.contains(&"Notify me when a spot frees up".to_owned()));
    assert!(offered.contains(&"Join as soon as there is room".to_owned()));
    app.win.menu = None;

    // A join refused offers waiting in its notice.
    app.client
        .dispatch(Action::RequestJoinVoice(lounge.to_owned()));
    let _ = app.sync();
    assert!(shows(&app, "This voice channel is full."));
    assert!(shows(&app, "Wait for a spot"));
    let _ = app.update(Message::WaitForSpot(Some(SpotWait {
        room: lounge.into(),
        join: true,
    })));
    assert_eq!(
        app.client.state().spot_wait,
        Some(SpotWait {
            room: lounge.into(),
            join: true,
        })
    );
    assert!(!shows(&app, "This voice channel is full."));
    assert!(shows(
        &app,
        &format!("Waiting for a spot in {name}: you'll join as soon as there is room.")
    ));
    open_place(&mut app, lounge, Point::new(80.0, 120.0), false);
    let offered = labels(&app);
    assert!(offered.contains(&"Stop waiting for a spot".to_owned()));
    assert!(!offered.contains(&"Notify me when a spot frees up".to_owned()));
    let _ =
        crate::place_menus::choose_place(&mut app, lounge.into(), MenuChoice::StopWaitingForSpot);
    assert_eq!(app.client.state().spot_wait, None);

    // The banner's Stop waiting does the same.
    let _ = crate::place_menus::choose_place(&mut app, lounge.into(), MenuChoice::NotifyWhenFree);
    assert!(shows(
        &app,
        &format!("Waiting for a spot in {name}: you'll be told when one frees up.")
    ));
    let _ = app.update(Message::WaitForSpot(None));
    assert_eq!(app.client.state().spot_wait, None);
}

/// Keyboard Sounds' switch and volume are kept, a switch past the list's
/// end goes back to Classic, and its dialog lists the switches.
#[test]
fn keyboard_sounds_keep_their_switch_and_volume() {
    use backcord_core::fun_sounds::Switch;
    let (mut app, folder) = super::preview();
    assert_eq!(
        crate::fun::switch(&app.layout.prefs),
        Switch::Classic,
        "Classic unless chosen"
    );
    let set = |app: &mut crate::app::App, pref| {
        let _ = app.settings_apply(crate::settings::Event::Pref(pref));
    };
    set(
        &mut app,
        crate::settings::Pref::KeyboardSwitch(Switch::Blue.index()),
    );
    set(&mut app, crate::settings::Pref::KeyboardVolume(60, true));
    assert_eq!(crate::fun::switch(&app.layout.prefs), Switch::Blue);
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!(kept.keyboard_switch, Some(Switch::Blue.index()));
    assert_eq!(kept.keyboard_volume, Some(60));
    set(&mut app, crate::settings::Pref::KeyboardSwitch(99));
    assert_eq!(crate::fun::switch(&app.layout.prefs), Switch::Classic);
}

/// Free Layout moves the server list, the channel list, the account panel
/// and the voice panel; the chat keeps the room between them, the choices
/// are kept, Arrange mode's bar shows, and Reset puts all back.
#[test]
fn free_layout_moves_the_windows_parts_and_keeps_them() {
    use crate::free_layout::Event;
    let (mut app, folder) = super::preview();
    let rail = crate::rail::shown(&app.layout);
    let sidebar = crate::sidebar::width(&app.layout);
    let left = crate::conversation::chat_left(&app);
    assert_eq!(left, rail + sidebar, "where it always was");
    let _ = app.update(Message::FreeLayout(Event::Arrange(true)));
    assert!(super::shows(&app, "Arrange the window"));
    let mut views = Vec::new();
    for (rail_right, sidebar_right, top, apart) in [
        (false, true, false, false),
        (true, true, true, false),
        (true, false, false, true),
    ] {
        let _ = app.update(Message::FreeLayout(Event::RailRight(rail_right)));
        let _ = app.update(Message::FreeLayout(Event::SidebarRight(sidebar_right)));
        let _ = app.update(Message::FreeLayout(Event::CardTop(top)));
        let _ = app.update(Message::FreeLayout(Event::VoiceApart(apart)));
        let at_left =
            if rail_right { 0.0 } else { rail } + if sidebar_right { 0.0 } else { sidebar };
        let at_right = rail + sidebar - at_left;
        assert_eq!(crate::conversation::chat_left(&app), at_left);
        assert!(crate::conversation::chat_right(&app) <= app.window.width - at_right);
        // It draws, the bar still over it.
        assert!(super::shows(&app, "Arrange the window"));
        if let Ok(snaps) = std::env::var("BACKCORD_FREE_LAYOUT_SNAPS") {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                app.shell.frame,
                app.view(),
            );
            let (width, height, rgba) = super::drawn(&mut ui);
            let picture = image::RgbaImage::from_raw(width, height, rgba).expect("a picture");
            picture
                .save(format!("{snaps}/free-layout-{}.png", views.len()))
                .expect("saved");
        }
        views.push(());
    }
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!(kept.ui_rail_right, Some(true));
    assert_eq!(kept.ui_sidebar_right, Some(false));
    assert_eq!(kept.ui_voice_apart, Some(true));
    let _ = app.update(Message::FreeLayout(Event::Reset));
    assert!(!crate::free_layout::moved(&app.layout));
    assert_eq!(crate::conversation::chat_left(&app), rail + sidebar);
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!(kept.ui_rail_right, None);
    let _ = app.update(Message::FreeLayout(Event::Arrange(false)));
    assert!(!super::shows(&app, "Arrange the window"));
}

/// Silent Edit, in Plugins, puts its row under Edit Message in one's own
/// message's menu, without files; chosen, it opens the edit as silent.
#[test]
fn silent_edit_opens_a_silent_edit_of_ones_own_message() {
    use backcord_core::chat::ChatMessage;
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "d:100".into(),
            author: "Me".into(),
            body: "tpyo".into(),
            timestamp: 1,
            own: true,
            can_edit: true,
            can_reply: true,
            ..Default::default()
        })]);
    });
    let open = |app: &mut App| {
        let _ = crate::menus::open_menu(app, 0, Point::new(400.0, 300.0));
        crate::menu_folds::unfold_all(app);
    };
    open(&mut app);
    assert!(
        !labels(&app).contains(&"Silent Edit".to_owned()),
        "off by default"
    );
    app.layout.prefs.silent_edit = Some(true);
    open(&mut app);
    assert!(
        labels(&app).contains(&"Silent Edit".to_owned()),
        "{:?}",
        labels(&app)
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Light(index(
        &app,
        "Silent Edit",
    ))));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(index(
        &app,
        "Silent Edit",
    ))));
    let edit = app.client.state().edit().expect("an edit");
    assert!(edit.silent);
    assert_eq!(edit.item, "d:100");
}

/// The DMs started since this was last asked, by whom they're with.
fn dms_started(app: &mut App) -> Vec<String> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::StartDm { id, discord: true } => Some(id),
            _ => None,
        })
        .collect()
}

/// A right click on a message's author in the inbox's Mentions opens their
/// menu, though the open channel doesn't know them: its Message closes the
/// inbox and starts their DM, which opens once Discord lists it.
#[test]
fn message_from_the_inbox_mentions_starts_the_persons_dm() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some(GENERAL.into());
    let _ = app.sync();
    let _ = app.update(Message::Bar(crate::window_bar::Event::Inbox));
    assert!(app.inbox.is_some());
    let _ = app.update(Message::Bar(crate::window_bar::Event::InboxPerson(
        "77".into(),
    )));
    assert_eq!(
        app.win.menu.as_ref().expect("a menu").place.as_deref(),
        Some("77")
    );
    let message = index(&app, "Message");
    let _ = std::mem::take(&mut app.client.sent);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(message)));
    assert!(app.inbox.is_none(), "the inbox gives way to the DM");
    assert_eq!(dms_started(&mut app), ["77"]);
}

/// A right click on a mention of someone whose DM is listed, in a server's
/// channel: Message leaves the server for the DM, and the app shows it.
#[test]
fn message_from_a_mention_opens_the_listed_dm() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.selected = Some(GENERAL.into());
    super::change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state
            .rooms
            .push(std::sync::Arc::new(backcord_core::chat::ChatRoom {
                id: "discord:@me:50".into(),
                name: "Cara".into(),
                direct: true,
                person: Some("3".into()),
                ..template
            }));
    });
    app.timeline.pressed_link = Some(("backcord:user/3".into(), app.pressed.get()));
    let _ = app.update(Message::Timeline(crate::timeline::Event::RowMenu(
        "any".into(),
        Point::new(300.0, 200.0),
    )));
    let message = index(&app, "Message");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(message)));
    let state = app.client.state();
    assert_eq!(state.selected.as_deref(), Some("discord:@me:50"));
    assert_eq!(state.navigation, Navigation::DirectMessages);
}

/// Someone's menu in a DM, as a mention or a group's member list opens it,
/// for someone who is neither a friend nor in a server open: Message starts
/// their DM, where it used to be missing.
#[test]
fn message_from_a_dm_starts_a_dm_with_a_stranger() {
    let (mut app, _folder) = super::preview();
    app.client.app = member_server(&["30"]);
    super::change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state
            .rooms
            .push(std::sync::Arc::new(backcord_core::chat::ChatRoom {
                id: "discord:@me:50".into(),
                name: "Cara".into(),
                direct: true,
                person: Some("3".into()),
                ..template
            }));
        state.selected = Some("discord:@me:50".into());
    });
    let _ = app.update(Message::PersonMenu("88".into(), Point::new(300.0, 200.0)));
    let message = index(&app, "Message");
    let _ = std::mem::take(&mut app.client.sent);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(message)));
    assert_eq!(dms_started(&mut app), ["88"]);
}
