//! The notice before a Server Boost ends, in the window: given once at each
//! of its days, kept in `layout.json`, only for a boost that ends, and none
//! with its switch off; and the server's page, which dates this account's.

use backcord_core::{
    application::{Action, Navigation},
    chat::{BoostSlot, BoostTerm, Event as Chat, InventoryAnswer},
    clock,
};

use super::{server::discord_server, shows};
use crate::{
    app::{App, Message},
    boost_ends::{Warned, came, subscription},
    boosts_page::Event,
};

const DAY: u64 = 86_400_000;
const SERVER: &str = "discord:10";

fn slot(id: &str, term: BoostTerm) -> BoostSlot {
    BoostSlot {
        id: id.into(),
        server: Some(SERVER.into()),
        since: None,
        canceled: false,
        term,
        cooldown: None,
    }
}

fn read(app: &mut App, slots: Vec<BoostSlot>) {
    app.client
        .apply(Chat::Inventory(InventoryAnswer::Boosts(Ok(slots))));
    let _ = app.sync();
}

/// What `layout.json` would start again with.
fn days(app: &App, id: &str) -> Option<u8> {
    app.layout.boost_warned.get(id).map(|told| told.days)
}

#[test]
fn a_boost_is_told_of_once_before_it_ends_and_never_as_it_renews() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    assert!(subscription(&app).is_some(), "to read them, once connected");
    let _ = came(&mut app);
    assert!(app.client.state().inventory.boosts.loading);
    assert!(subscription(&app).is_none(), "while they're read");
    let now = clock::now_ms();
    let slots = vec![
        slot("1", BoostTerm::Ends(now + 5 * DAY)),
        slot("2", BoostTerm::Renews(now + DAY / 2)),
        slot("3", BoostTerm::Paid(now + DAY / 2)),
        slot("4", BoostTerm::Unknown),
        slot("5", BoostTerm::Ends(now + 30 * DAY)),
    ];
    read(&mut app, slots.clone());
    let _ = app.update(Message::Boosts(Event::Ending));
    assert_eq!(days(&app, "1"), Some(7));
    assert_eq!(days(&app, "3"), Some(1));
    for id in ["2", "4", "5"] {
        assert_eq!(days(&app, id), None, "{id}");
    }
    let told = app.layout.boost_warned.clone();
    let _ = came(&mut app);
    assert_eq!(app.layout.boost_warned, told, "once each");
    // As a restart reads it back.
    let kept = serde_json::to_value(&told).expect("told");
    let again: Warned = serde_json::from_value(kept).expect("read back");
    assert_eq!(again, told);
    // Nothing ends: no timer at rest.
    read(&mut app, vec![slots[1].clone(), slots[3].clone()]);
    assert!(subscription(&app).is_none());
}

#[test]
fn its_switch_off_reads_nothing_and_tells_nothing() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.layout.prefs.boost_ending = Some(false);
    assert!(subscription(&app).is_none());
    let _ = came(&mut app);
    assert!(!app.client.state().inventory.boosts.loading);
    let ends = clock::now_ms() + DAY / 2;
    read(&mut app, vec![slot("1", BoostTerm::Ends(ends))]);
    let _ = came(&mut app);
    assert!(app.layout.boost_warned.is_empty());
}

#[test]
fn a_servers_page_dates_this_accounts_boosts_there() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.shell.frame = iced::Size::new(1600.0, 2400.0);
    crate::window_bar::fit_window(&mut app);
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::OpenBoosts);
    assert!(
        app.client.state().inventory.boosts.loading,
        "read with the page"
    );
    let ends = clock::now_ms() + 12 * DAY;
    let mut elsewhere = slot("2", BoostTerm::Renews(ends));
    elsewhere.server = Some("discord:11".into());
    read(&mut app, vec![slot("1", BoostTerm::Ends(ends)), elsewhere]);
    let day = clock::profile_day(ends / 1000);
    assert!(shows(&app, "Your Boosts on this server"));
    assert!(shows(&app, format!("Ends on {day} (in 12 days)").as_str()));
    assert!(shows(&app, "Free to move now"));
    assert!(!shows(
        &app,
        format!("Renews on {day} (in 12 days)").as_str()
    ));
}
