//! My Channel Order (`own_order.rs`): a server's channels dragged into an
//! order only this computer has, and the server's again.

use std::{collections::BTreeSet, sync::Arc};

use backcord_core::{
    application::{Action, Navigation},
    backcord_discord::ready::permission,
};
use iced::Point;

use super::{server::discord_server, shows};
use crate::{
    app::{App, Message},
    controls::Check,
    menus::MenuAct,
    own_order::{At, Event, OwnOrder, Placed, Spot, aim, kept, message},
    settings::place_tools_page::PlaceTools,
    sidebar::SideRow,
};

const SERVER: &str = "discord:10";
const TALK: &str = "discord:10:4";
const LATER: &str = "discord:10:5";
const GENERAL: &str = "discord:10:11";
const LOUNGE: &str = "discord:10:14";

/// The server open, for who may arrange its channels, with the plug-in on.
fn server() -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(permission::MANAGE_CHANNELS, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    let on = PlaceTools::ChannelOrder.key().to_owned();
    app.layout.prefs.ms1_on.insert(on, true);
    let _ = app.sync();
    (app, folder)
}

fn arranging() -> (App, tempfile::TempDir) {
    let (mut app, folder) = server();
    choose(&mut app, &format!("order|{SERVER}"));
    assert!(app.sidebar.own.is_some());
    (app, folder)
}

fn choose(app: &mut App, key: &str) {
    let _ = crate::place_tools::menu_act(app, key, iced::Task::none());
}

fn act(app: &mut App, event: Event) {
    let _ = app.update(message(event));
}

/// The categories and channels listed, by id.
fn listed(app: &App) -> Vec<&str> {
    app.sidebar
        .rows
        .iter()
        .filter_map(|row| match row {
            SideRow::Heading { fold, .. } => Some(fold.as_str()),
            SideRow::Room(room) => Some(room.id.as_str()),
            _ => None,
        })
        .collect()
}

/// Holds what's held with its middle there.
fn hold(app: &mut App, middle: f32) {
    let mode = app.sidebar.own.as_ref().expect("arranging");
    let held = mode.held.as_ref().expect("held");
    if let Some(spot) = aim(&app.sidebar.rows, held, middle) {
        act(app, Event::Over(spot));
    }
    let mode = app.sidebar.own.as_ref().expect("arranging");
    let held = mode.held.as_ref().expect("held");
    assert_eq!(aim(&app.sidebar.rows, held, middle), None, "it stays there");
}

/// The keys of this plug-in's rows in the menu of the place `id`.
fn menu(app: &mut App, id: &str) -> Vec<String> {
    let _ = crate::place_menus::open_place_menu(app, id, Point::new(80.0, 44.0), id == SERVER);
    crate::menu_folds::unfold_all(app);
    let menu = app.win.menu.take().expect("a menu");
    menu.rows
        .iter()
        .filter(|row| matches!(row.act, MenuAct::PlaceTools))
        .map(|row| row.key.clone())
        .collect()
}

/// Chosen in the menu itself, it closes it: the list to drag is under it.
#[test]
fn arranging_closes_the_menu_it_was_chosen_in() {
    let (mut app, _folder) = server();
    let pick = |app: &mut App| {
        let _ = crate::place_menus::open_place_menu(app, SERVER, Point::new(80.0, 44.0), true);
        crate::menu_folds::unfold_all(app);
        let rows = &app.win.menu.as_ref().expect("a menu").rows;
        let key = format!("order|{SERVER}");
        let at = rows.iter().position(|row| row.key == key).expect("its row");
        let check = rows[at].check;
        let _ = crate::menus::choose(app, at);
        assert!(app.win.menu.is_none(), "closed");
        assert!(app.sidebar.own.is_some(), "arranging");
        check
    };
    assert_eq!(pick(&mut app), Check::None);
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 50.0);
    act(&mut app, Event::Drop);
    act(&mut app, Event::Done);
    // With an order kept it's ticked, and closes the menu all the same.
    assert_eq!(pick(&mut app), Check::Current);
}

#[test]
fn an_order_of_ones_own_is_kept_here_and_never_sent() {
    let (mut app, _folder) = server();
    assert_eq!(menu(&mut app, SERVER), [format!("order|{SERVER}")]);
    choose(&mut app, &format!("order|{SERVER}"));
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(shows(
        &app,
        "Only you see this order. Drag what you want to move."
    ));
    assert!(app.sidebar.places.ids.is_empty(), "no real move starts");
    app.client.sent.clear();

    // The Lounge over #general, voice over text.
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 50.0);
    assert_eq!(listed(&app), [TALK, LOUNGE, GENERAL, LATER]);
    assert!(kept(&app.layout.prefs, SERVER).is_none(), "not let go yet");
    act(&mut app, Event::Drop);
    act(&mut app, Event::Done);
    assert!(app.sidebar.own.is_none());
    assert_eq!(listed(&app), [TALK, LOUNGE, GENERAL, LATER], "it stays");
    assert!(kept(&app.layout.prefs, SERVER).is_some());
    assert!(app.client.sent.is_empty(), "Discord hears nothing");

    // One way back, from the menu.
    assert_eq!(
        menu(&mut app, SERVER),
        [format!("order|{SERVER}"), format!("order_back|{SERVER}")]
    );
    choose(&mut app, &format!("order_back|{SERVER}"));
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(app.layout.prefs.ms1_text.is_empty());
}

#[test]
fn a_channel_under_another_category_is_there_on_this_screen_alone() {
    let (mut app, _folder) = arranging();
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 1000.0);
    assert_eq!(listed(&app), [TALK, GENERAL, LATER, LOUNGE]);
    assert!(shows(&app, "Only here: on the server it's in Talk."));
    act(&mut app, Event::Drop);
    act(&mut app, Event::Done);
    assert_eq!(listed(&app), [TALK, GENERAL, LATER, LOUNGE]);
    // The core has it where it is.
    let real = app.client.app.category_of(LOUNGE);
    assert_eq!(real.as_deref(), Some(TALK));

    // Its menu puts it back, and leaves the rest.
    let put = format!("order_put|{LOUNGE}");
    assert_eq!(menu(&mut app, LOUNGE), std::slice::from_ref(&put));
    choose(&mut app, &put);
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(menu(&mut app, LOUNGE).is_empty());
}

#[test]
fn a_category_goes_with_its_channels() {
    let (mut app, _folder) = arranging();
    act(&mut app, Event::Take(TALK.into()));
    assert_eq!(listed(&app), [TALK, LATER], "they go into its heading");
    hold(&mut app, 1000.0);
    assert_eq!(listed(&app), [LATER, TALK]);
    act(&mut app, Event::Drop);
    assert_eq!(listed(&app), [LATER, TALK, GENERAL, LOUNGE]);
}

#[test]
fn a_folded_category_takes_a_channel_last_and_escape_puts_it_back() {
    let (mut app, _folder) = arranging();
    let folded = BTreeSet::from([LATER.to_owned()]);
    app.layout.collapsed.insert(SERVER.into(), folded);
    act(&mut app, Event::Take(GENERAL.into()));
    hold(&mut app, 1000.0);
    assert_eq!(listed(&app), [TALK, LOUNGE, LATER, GENERAL], "while held");
    act(&mut app, Event::Home);
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    hold(&mut app, 1000.0);
    act(&mut app, Event::Cancel);
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(kept(&app.layout.prefs, SERVER).is_none());

    // The way back can be taken back.
    act(&mut app, Event::Take(GENERAL.into()));
    hold(&mut app, 1000.0);
    act(&mut app, Event::Drop);
    let order = kept(&app.layout.prefs, SERVER);
    assert!(order.is_some());
    act(&mut app, Event::Back);
    assert!(kept(&app.layout.prefs, SERVER).is_none());
    act(&mut app, Event::Undo);
    assert_eq!(kept(&app.layout.prefs, SERVER), order);

    // Another place ends the arranging.
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert!(app.sidebar.own.is_none());
}

#[test]
fn a_real_move_waits_for_the_servers_order() {
    let (mut app, _folder) = arranging();
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 50.0);
    act(&mut app, Event::Drop);
    act(&mut app, Event::Done);
    let drag = |app: &mut App| {
        let place = app.sidebar.places.ids.iter().position(|id| id == GENERAL);
        let place = place.expect("#general has a place");
        let _ = app.update(Message::Arrange(crate::arrange::Event::Start(place, 10.0)));
    };
    drag(&mut app);
    assert!(app.sidebar.arranging.is_none());
    assert!(app.client.state().notice.is_some(), "it says why");
    choose(&mut app, &format!("order_back|{SERVER}"));
    drag(&mut app);
    assert!(app.sidebar.arranging.is_some());
}

/// Dragged away and back, it's the server's order again, so real moves work.
#[test]
fn a_channel_put_back_by_hand_leaves_no_order() {
    let (mut app, _folder) = arranging();
    for middle in [50.0, 1000.0] {
        act(&mut app, Event::Take(LOUNGE.into()));
        hold(&mut app, middle);
        act(&mut app, Event::Drop);
        assert!(kept(&app.layout.prefs, SERVER).is_some());
    }
    // Under #general again, where the server has it.
    act(&mut app, Event::Take(LOUNGE.into()));
    let after = Spot {
        group: TALK.into(),
        at: At::After(GENERAL.into()),
    };
    act(&mut app, Event::Over(after));
    act(&mut app, Event::Drop);
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(app.layout.prefs.ms1_text.is_empty());
    assert!(!crate::own_order::refuses_move(&mut app));
}

#[test]
fn an_order_put_away_in_settings_goes_from_the_list_too() {
    let (mut app, _folder) = arranging();
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 50.0);
    act(&mut app, Event::Drop);
    let order = kept(&app.layout.prefs, SERVER);
    app.layout.prefs.ms1_text.clear();
    let _ = app.sync();
    assert!(app.sidebar.own.is_some(), "still arranging");
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    act(&mut app, Event::Undo);
    assert_eq!(kept(&app.layout.prefs, SERVER), order);
}

/// A category this account can't see, with a channel it can, stays where the
/// server has it.
#[test]
fn a_hidden_category_keeps_its_place() {
    let (mut app, _folder) = server();
    let state = &mut app.client.app.state;
    let first = state.rooms.iter().position(|room| room.id == GENERAL);
    let first = first.expect("#general");
    let mut room = (*state.rooms[first]).clone();
    room.id = "discord:10:12".into();
    room.category_id = Some("discord:10:9".into());
    room.category = "Secret".into();
    let channels = &mut Arc::make_mut(&mut state.servers[0]).channels;
    channels.push(room.id.clone());
    state.rooms.insert(first, Arc::new(room));
    let categories = app.client.app.categories(SERVER);
    let order = OwnOrder::default();
    let placed = Placed::new(&order, app.client.state(), SERVER, &categories);
    let ids: Vec<&str> = placed.categories.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, ["discord:10:9", TALK, LATER]);
}

#[test]
fn it_is_off_unless_turned_on() {
    let (mut app, _folder) = arranging();
    act(&mut app, Event::Take(LOUNGE.into()));
    hold(&mut app, 50.0);
    act(&mut app, Event::Drop);
    app.layout.prefs.ms1_on.clear();
    let _ = app.sync();
    assert!(app.sidebar.own.is_none());
    assert_eq!(listed(&app), [TALK, GENERAL, LOUNGE, LATER]);
    assert!(menu(&mut app, SERVER).is_empty());
    assert!(crate::own_order::subscription(&app).is_none());
}
