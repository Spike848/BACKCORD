//! Nitro, Subscriptions and Billing in the preview: the plans with their
//! prices, an order's dialog that says all it costs, and that nothing goes
//! while the window is locked or Stream Proof is on.

use backcord_core::application::{BillingInput, OrderStage};
use iced::keyboard::{Key, key};

use super::{interact, present, preview, shows};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn confirm() -> Message {
    Message::Settings(Event::Billing(BillingInput::Confirm))
}

#[test]
fn subscribing_says_what_it_costs_before_it_goes() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Nitro);
    assert!(shows(&app, "No Nitro"));
    assert!(shows(&app, "€2.99 EUR every month"));
    assert!(shows(&app, "€99.99 EUR every year"));
    interact(&mut app, |ui| {
        ui.click("Subscribe").expect("the first plan's button");
    });
    assert!(shows(&app, "Nitro Basic, monthly"));
    assert!(shows(&app, "Charged now"));
    assert!(shows(&app, "Visa ending in 4242"));
    assert!(shows(&app, "Pay €9.99 EUR"));
    interact(&mut app, |ui| {
        ui.click("Pay €9.99 EUR").expect("the button that pays");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Charged now"), "Escape closed it");
}

#[test]
fn subscriptions_and_billing_show_what_there_is() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Subscriptions);
    assert!(shows(&app, "You have no subscriptions."));
    open(&mut app, Section::Billing);
    assert!(shows(&app, "Visa ending in 4242"));
    assert!(shows(&app, "Expires 12/2030"));
    assert!(shows(&app, "No payments yet."));
    interact(&mut app, |ui| {
        ui.click("Remove").expect("the method's button");
    });
    assert!(shows(&app, "Remove Payment Method"));
    let _ = app.close_settings();
    let billing = &app.client.state().billing;
    assert!(billing.overview.value.is_none() && billing.asking.is_none());
}

#[test]
fn nothing_is_paid_while_locked_or_shown_to_others() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Nitro);
    interact(&mut app, |ui| {
        ui.click("Subscribe").expect("the first plan's button");
    });
    // As though linked: only the window's own rules are left.
    app.client.app.state.preview = false;
    app.client.app.state.discord_online = true;
    let stage = |app: &App| {
        let order = app.client.state().billing.order.as_ref();
        order.map(|order| order.stage.clone())
    };
    app.stream_proof.active = true;
    let _ = app.settings_event(Event::Billing(BillingInput::Confirm));
    assert_eq!(stage(&app), Some(OrderStage::Review));
    assert!(app.client.state().billing.error.is_some());
    app.stream_proof.active = false;
    app.lock.locked = true;
    let _ = app.settings_event(Event::Billing(BillingInput::Confirm));
    assert_eq!(stage(&app), Some(OrderStage::Review));
    assert!(crate::app_lock::refuses(&confirm()));
}
