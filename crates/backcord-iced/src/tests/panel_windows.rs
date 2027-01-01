//! The member list, the search's results and a DM's profile in windows of
//! their own (`panel_windows.rs`).

use backcord_core::application::{Action, Navigation, Search};
use iced::{
    Point, Settings, Size,
    keyboard::{Key, Modifiers, key::Named},
    window,
};
use iced_test::Simulator;

use super::{change, keyed, preview, shows};
use crate::{
    app::{App, Message},
    looks::MemberLine,
    members,
    panel_windows::{self, Event, Panel},
    shell,
};

const BUTTON: &str = "Open in Its Own Window";

/// `panel` out, by its button: its window.
fn out(app: &mut App, panel: Panel) -> window::Id {
    let _ = app.update(Message::PanelWindow(Event::Open(panel)));
    let id = app.panels.ids().last().expect("out");
    assert!(panel_windows::is_panel(app, id));
    id
}

fn told(app: &mut App, event: shell::Event) {
    let _ = app.update(Message::Shell(event));
}

fn from(app: &mut App, id: window::Id, message: Message) {
    let _ = app.update(Message::InPanel(id, Box::new(message)));
}

fn key(app: &mut App, named: Named) {
    let _ = app.update(Message::Key(Key::Named(named), Modifiers::empty()));
}

/// Whether the window `id` has `text`.
fn finds(app: &App, id: window::Id, text: &str) -> bool {
    let size = Size::new(420.0, 700.0);
    Simulator::with_size(Settings::default(), size, app.view_of(id))
        .find(text)
        .is_ok()
}

/// Someone the member list has a row for: their id and name.
fn someone(app: &App) -> (String, String) {
    app.roster
        .lines
        .iter()
        .find_map(|line| match line {
            MemberLine::Member(look) => Some((look.id.clone(), look.name.clone())),
            MemberLine::Heading { .. } => None,
        })
        .expect("a member")
}

fn to_a_dm(app: &mut App) {
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
}

fn a_search(app: &mut App) {
    change(app, |state| {
        for room in &mut state.rooms {
            std::sync::Arc::make_mut(room).capabilities.search = true;
        }
        let place = state.search_place().expect("a place to search");
        state.search = Some(Search {
            place,
            query: "seeds".into(),
            ..Default::default()
        });
    });
}

#[test]
fn the_member_list_leaves_the_main_window_and_comes_back_as_its_own_closes() {
    let (mut app, _folder) = preview();
    let words = |app: &App| keyed(app).into_iter().any(|(words, ..)| words == BUTTON);
    assert!(words(&app), "the list has the button");
    assert!(crate::conversation::side_width(&app) > 0.0);
    let id = out(&mut app, Panel::Members);
    assert_ne!(Some(id), app.shell.window);
    assert_eq!(app.title(id), "Members - BACKCORD");
    assert!(!crate::header::members_shown(&app));
    assert_eq!(
        crate::conversation::side_width(&app),
        0.0,
        "the chat's room"
    );
    assert!(
        panel_windows::members_listed(&app),
        "kept made for its window"
    );
    assert!(!words(&app));
    let (_, name) = someone(&app);
    assert!(finds(&app, id, &name));
    // Asked for again, the same one comes forward: by the header's button too.
    let _ = app.update(Message::PanelWindow(Event::Open(Panel::Members)));
    let _ = app.update(Message::Members(members::Event::Toggle));
    assert_eq!(app.panels.ids().collect::<Vec<_>>(), [id]);
    assert!(!app.roster.hidden);
    told(&mut app, shell::Event::CloseRequested(id));
    assert!(!app.panels.any());
    assert!(crate::header::members_shown(&app) && words(&app));
}

#[test]
fn the_results_and_the_profile_go_out_and_back_too() {
    let (mut app, _folder) = preview();
    a_search(&mut app);
    assert!(crate::search::beside(&app));
    let results = out(&mut app, Panel::Search);
    assert!(crate::search::search_shown(&app) && !crate::search::beside(&app));
    assert!(
        crate::header::members_shown(&app),
        "the member list has its place back"
    );
    assert!(finds(&app, results, "Filters"));
    to_a_dm(&mut app);
    assert!(crate::profile::panel_shown(&app));
    let profile = out(&mut app, Panel::Profile);
    assert!(!crate::profile::panel_shown(&app) && !shows(&app, "View Full Profile"));
    assert!(finds(&app, profile, "View Full Profile"));
    // Its header's button brings it forward, and hides nothing.
    let _ = app.update(Message::Profile(crate::profile::Event::TogglePanel));
    assert!(app.client.state().profile_panel);
    from(
        &mut app,
        profile,
        Message::PanelWindow(Event::Close(Panel::Profile)),
    );
    assert!(crate::profile::panel_shown(&app));
    assert_eq!(app.panels.shown(), [Panel::Search]);
}

#[test]
fn a_panel_follows_the_open_channel() {
    let (mut app, _folder) = preview();
    let list = out(&mut app, Panel::Members);
    let none = "This conversation has no member list.";
    assert!(!finds(&app, list, none));
    to_a_dm(&mut app);
    assert!(finds(&app, list, none), "a DM with one person has none");
    let profile = out(&mut app, Panel::Profile);
    assert!(finds(&app, profile, "View Full Profile"));
}

/// Each kind keeps its own place, which the next start opens it at.
#[test]
fn each_panel_opens_where_it_was_left() {
    let (mut app, _folder) = preview();
    let id = out(&mut app, Panel::Members);
    told(
        &mut app,
        shell::Event::ResizedIn(id, Size::new(500.0, 620.0)),
    );
    told(&mut app, shell::Event::At(id, Some([-900, 40])));
    let kept = app.layout.video_windows.expect("kept");
    assert_eq!(
        kept.of(Panel::Members).map(|place| place.position),
        Some([-900, 40])
    );
    assert!(kept.of(Panel::Search).is_none() && kept.pip.is_none());
    assert_ne!(app.shell.position, Some([-900, 40]), "not the main one's");
    told(&mut app, shell::Event::Closed(id));
    let again = out(&mut app, Panel::Members);
    let (_, size) = app.panels.sized(again).expect("out");
    assert!((size.width - 500.0).abs() < 1.0 && (size.height - 620.0).abs() < 1.0);
}

#[test]
fn what_opens_from_a_panel_shows_in_its_window_and_escape_closes_it_first() {
    let (mut app, _folder) = preview();
    let id = out(&mut app, Panel::Members);
    told(&mut app, shell::Event::Focused(id, true));
    let (user, _) = someone(&app);
    from(
        &mut app,
        id,
        Message::Members(members::Event::Open(user.clone())),
    );
    assert!(app.profiles.card.is_some());
    assert!(app.panels.cards_in(Some(id)) && !app.panels.cards_in(None));
    from(
        &mut app,
        id,
        Message::PersonMenu(user.clone(), Point::new(60.0, 200.0)),
    );
    assert!(app.win.menu.is_some());
    assert!(app.panels.menu_in(Some(id)) && !app.panels.menu_in(None));
    key(&mut app, Named::Escape);
    assert!(app.win.menu.is_none() && app.panels.any());
    if app.profiles.card.is_some() {
        key(&mut app, Named::Escape);
        assert!(app.profiles.card.is_none() && app.panels.any());
    }
    key(&mut app, Named::Escape);
    assert!(!app.panels.any(), "then the window");
    // The main window's own stay its own.
    let _ = app.update(Message::PersonMenu(user, Point::new(60.0, 200.0)));
    assert!(app.panels.menu_in(None));
}

/// As a press outside them does.
#[test]
fn a_menu_closes_as_another_window_takes_the_keys() {
    let (mut app, _folder) = preview();
    let main = app.shell.window.expect("open");
    let id = out(&mut app, Panel::Members);
    let (user, _) = someone(&app);
    told(&mut app, shell::Event::Focused(id, true));
    from(
        &mut app,
        id,
        Message::PersonMenu(user.clone(), Point::new(60.0, 200.0)),
    );
    told(&mut app, shell::Event::Focused(id, false));
    told(&mut app, shell::Event::Focused(main, true));
    assert!(app.win.menu.is_none());
    let _ = app.update(Message::PersonMenu(user, Point::new(60.0, 200.0)));
    told(&mut app, shell::Event::Focused(id, true));
    assert!(app.win.menu.is_none());
}

#[test]
fn a_panel_closes_with_the_main_window() {
    let (mut app, _folder) = preview();
    let _ = out(&mut app, Panel::Members);
    let _ = app.drop_window_keeping(crate::app::Keep::default());
    assert!(!app.panels.any());
    // With none to go back to, none opens.
    app.shell.window = None;
    let _ = app.update(Message::PanelWindow(Event::Open(Panel::Members)));
    assert!(!app.panels.any());
}

#[test]
fn app_lock_takes_the_panels_and_gives_them_back() {
    let (mut app, _folder) = preview();
    let id = out(&mut app, Panel::Members);
    let (user, name) = someone(&app);
    from(&mut app, id, Message::Members(members::Event::Open(user)));
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = crate::app_lock::shut(&mut app);
    assert!(!app.panels.any() && app.profiles.card.is_none());
    assert!(!finds(&app, id, &name), "nothing of it under the lock");
    let _ = app.update(Message::PanelWindow(Event::Open(Panel::Members)));
    assert!(!app.panels.any(), "nor one asked for meanwhile");
    let _ = crate::app_lock::shut(&mut app);
    let _ = crate::app_lock::open(&mut app);
    assert_eq!(app.panels.shown(), [Panel::Members]);
}

/// The graphics card lost under App Lock forgot them.
#[test]
fn a_panel_under_app_lock_outlives_a_lost_gpu() {
    let (mut app, _folder) = preview();
    let _ = out(&mut app, Panel::Members);
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = crate::app_lock::shut(&mut app);
    let _ = app.update(Message::Shell(shell::Event::CloseLost));
    let _ = app.update(Message::Shell(shell::Event::OpenLost));
    assert!(!app.panels.any(), "still locked");
    let _ = crate::app_lock::open(&mut app);
    assert_eq!(app.panels.shown(), [Panel::Members]);
}

#[test]
fn a_panel_closes_as_the_account_is_left() {
    let (mut app, _folder) = preview();
    let _ = out(&mut app, Panel::Members);
    app.account_left();
    let _ = app.sync();
    assert!(!app.panels.any());
}

/// Without one out, nothing is kept of them and no message is looked at.
#[test]
fn with_no_panel_out_nothing_is_kept() {
    let (mut app, _folder) = preview();
    assert!(panel_windows::begins(&mut app, &Message::Nothing).is_none());
    let id = out(&mut app, Panel::Members);
    assert!(app.others_show());
    // Stream Proof hides it with the others, and waits for it.
    assert!(app.own_windows().contains(&id));
    told(&mut app, shell::Event::Focused(id, true));
    told(&mut app, shell::Event::Closed(id));
    assert!(app.panels.focused().is_none() && app.panels.ids().next().is_none());
    assert!(panel_windows::begins(&mut app, &Message::Nothing).is_none());
    assert!(!app.others_show());
}
