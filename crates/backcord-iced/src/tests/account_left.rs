//! An account left, switched or signed out: what its backend still says of
//! it isn't taken in for the next one.

use backcord_core::chat::{Event, ShopAnswer, ShopCatalog};

use super::preview;

/// The old account's Shop, with its Orbs, as it answers late.
fn late() -> Event {
    Event::Shop(ShopAnswer::Loaded(Ok(ShopCatalog {
        orbs: Some(4321),
        ..ShopCatalog::default()
    })))
}

fn orbs(app: &crate::app::App) -> Option<u64> {
    let shop = &app.client.state().shop;
    shop.catalog.value.as_ref().and_then(|found| found.orbs)
}

#[test]
fn an_answer_for_the_account_left_never_reaches_the_next() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.take_in(generation, vec![late()]);
    assert_eq!(orbs(&app), Some(4321), "while it's in use");
    // In the batch the switch came in, and in one after it.
    let switched = Event::AccountSwitched {
        restart: false,
        failed: None,
    };
    app.take_in(generation, vec![switched, late()]);
    assert_eq!(orbs(&app), None);
    app.take_in(generation, vec![late()]);
    assert_eq!(orbs(&app), None);
    // Why it ended is still said.
    app.take_in(generation, vec![Event::Error("Gone.".into())]);
    assert_eq!(app.client.state().notice.as_deref(), Some("Gone."));
}

#[test]
#[cfg(not(feature = "matrix"))]
fn nor_does_one_for_a_login_discord_ended() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.take_in(generation, vec![Event::DiscordUnlinked, late()]);
    assert!(app.backend_left);
    assert_ne!(orbs(&app), Some(4321));
}

#[test]
fn a_backend_replaced_is_no_longer_heard() {
    let (mut app, _folder) = preview();
    app.backend_generation += 1;
    let before = app.backend_generation - 1;
    app.take_in(before, vec![late()]);
    assert_ne!(orbs(&app), Some(4321));
}
