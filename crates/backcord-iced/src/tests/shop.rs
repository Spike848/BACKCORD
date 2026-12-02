//! Discord's Shop: its screen's cards, priced and owned, the details a card
//! opens, and the checkout, which shows the payment method and the total
//! before its Buy.

use backcord_core::application::{Action, DmScreen, Navigation, ShopFilter, ShopInput};

use super::{interact, preview, shows};

#[test]
fn the_shop_shows_prices_and_its_checkout_the_total_before_buy() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    let _ = app.sync();
    assert!(shows(&app, "Search the Shop") || shows(&app, "Ghostly"));
    assert!(shows(&app, "Ghost"));
    assert!(shows(&app, "€5.99 or 1,200 Orbs"));
    assert!(shows(&app, "Owned"), "Wisp is the account's");
    // The filters narrow it.
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::Bundles)));
    let _ = app.sync();
    assert!(shows(&app, "Haunted") && !shows(&app, "Bonsai"));
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::All)));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Ghost").expect("Ghost's card");
    });
    assert!(shows(&app, "Claim with Orbs") && shows(&app, "Buy Gift"));
    interact(&mut app, |ui| {
        ui.click("Buy").expect("Buy");
    });
    assert!(shows(&app, "Checkout"));
    assert!(shows(&app, "Visa ending in 4242"));
    assert!(shows(&app, "Total Due"));
    assert!(shows(&app, "€5.99 (EUR)"));
    // Buy is the only thing that buys; the preview can't.
    interact(&mut app, |ui| {
        ui.click("Buy").expect("the checkout's Buy");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    app.client.dispatch(Action::Shop(ShopInput::CloseCheckout));
    let _ = app.sync();
    assert!(!shows(&app, "Total Due"));
}
