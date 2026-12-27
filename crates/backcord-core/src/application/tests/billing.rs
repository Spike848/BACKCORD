//! Nitro, Subscriptions and Billing: an order is sent once, only at a price
//! shown and through a method that's there; nothing goes in the preview,
//! offline or while the screen is shared; and what was read goes with
//! Settings.

use backcord_discord::billing::{Invoice, Kind, Overview, Quote, Status, Subscription, Went};

use super::*;
use crate::application::{BillingInput, BillingQuestion, OrderStage};
use crate::chat::{BillingAnswer, BillingAsk, BillingMethod, BillingPurpose, SavedMethod};

fn input(app: &mut Application, input: BillingInput) -> Vec<Effect> {
    app.dispatch(Action::Billing(input))
}

fn answer(app: &mut Application, answer: BillingAnswer) -> Vec<Effect> {
    app.apply(Event::Billing(answer))
}

fn asked(effects: &[Effect]) -> Option<&BillingAsk> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::Billing(ask))) => Some(ask),
        _ => None,
    })
}

fn quote(total: i64) -> Quote {
    let invoice = Invoice {
        subtotal: total,
        tax: 0,
        total,
        currency: "eur".into(),
        exponent: 2,
        tax_inclusive: true,
        from: None,
        until: None,
    };
    Quote {
        now: Some(invoice.clone()),
        renewal: invoice,
        renews: 1,
    }
}

fn card(id: &str) -> BillingMethod {
    BillingMethod {
        source: SavedMethod {
            id: id.into(),
            kind: 1,
            brand: Some("visa".into()),
            last_4: Some("4242".into()),
            email: None,
            invalid: false,
            default: true,
        },
        expires: None,
    }
}

fn read(app: &mut Application, methods: Vec<BillingMethod>) {
    app.state.discord_online = true;
    assert_eq!(
        asked(&input(app, BillingInput::Load)),
        Some(&BillingAsk::Overview)
    );
    answer(
        app,
        BillingAnswer::Overview(Ok(Box::new(Overview {
            subscriptions: vec![Subscription {
                id: "10".into(),
                kind: Kind::Nitro,
                status: Status::Active,
                items: vec![],
                next_items: vec![],
                name: None,
                currency: "eur".into(),
                ends: Some(1),
                trial_ends: None,
                source: None,
                elsewhere: false,
                renewal: None,
            }],
            methods,
            plans: vec![],
        }))),
    );
}

fn subscribe() -> BillingInput {
    BillingInput::Order(BillingPurpose::Subscribe { plan: "100".into() })
}

/// Opens an order and gives it a price: its checkout's id.
fn priced(app: &mut Application, total: i64) -> String {
    let effects = input(app, subscribe());
    let Some(BillingAsk::Quote {
        load_id, source, ..
    }) = asked(&effects)
    else {
        panic!("a price is asked for");
    };
    let (load_id, source) = (load_id.clone(), source.clone());
    assert!(input(app, BillingInput::Confirm).is_empty(), "no price yet");
    answer(
        app,
        BillingAnswer::Quote {
            source,
            load_id: load_id.clone(),
            result: Ok(quote(total)),
        },
    );
    load_id
}

fn stage(app: &Application) -> &OrderStage {
    &app.state.billing.order.as_ref().expect("an order").stage
}

#[test]
fn an_order_is_sent_once_with_the_price_shown() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    let load_id = priced(&mut app, 999);
    let effects = input(&mut app, BillingInput::Confirm);
    let Some(BillingAsk::Pay(order)) = asked(&effects) else {
        panic!("the order is sent");
    };
    assert_eq!(
        (order.quote.clone(), &order.load_id),
        (quote(999), &load_id)
    );
    assert!(input(&mut app, BillingInput::Confirm).is_empty(), "once");
    input(&mut app, BillingInput::Close);
    assert_eq!(stage(&app), &OrderStage::Sending, "it stays while sent");
    let went = Went::Done;
    let effects = answer(&mut app, BillingAnswer::Paid { load_id, went });
    assert_eq!(asked(&effects), Some(&BillingAsk::Overview), "read again");
    assert_eq!(stage(&app), &OrderStage::Done);
    assert!(input(&mut app, BillingInput::Confirm).is_empty());
}

#[test]
fn a_changed_price_asks_again_and_a_declined_card_can_try_again() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    let load_id = priced(&mut app, 999);
    input(&mut app, BillingInput::Confirm);
    let went = Went::Repriced(quote(1099));
    let sent = answer(
        &mut app,
        BillingAnswer::Paid {
            load_id: load_id.clone(),
            went,
        },
    );
    assert!(sent.is_empty());
    let order = app.state.billing.order.as_ref().unwrap();
    assert!(order.repriced && order.stage == OrderStage::Review);
    let effects = input(&mut app, BillingInput::Confirm);
    let Some(BillingAsk::Pay(order)) = asked(&effects) else {
        panic!("the order is sent");
    };
    assert_eq!(order.quote, quote(1099));
    let went = Went::Refused("declined".into());
    let effects = answer(
        &mut app,
        BillingAnswer::Paid {
            load_id: load_id.clone(),
            went,
        },
    );
    let Some(BillingAsk::Quote { load_id: next, .. }) = asked(&effects) else {
        panic!("the price is read again");
    };
    assert_ne!(*next, load_id, "another try is another order");
    assert!(matches!(stage(&app), OrderStage::Refused(_)));
}

/// The same checkout goes on after no answer: Discord charges it once.
#[test]
fn an_order_without_an_answer_is_not_sent_again_by_itself() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    let load_id = priced(&mut app, 999);
    input(&mut app, BillingInput::Confirm);
    let effects = answer(
        &mut app,
        BillingAnswer::Paid {
            load_id: load_id.clone(),
            went: Went::Unsure("no answer".into()),
        },
    );
    assert!(!matches!(asked(&effects), Some(BillingAsk::Pay(_))));
    assert_eq!(stage(&app), &OrderStage::Unanswered { looked: false });
    assert!(input(&mut app, BillingInput::Confirm).is_empty());
    input(&mut app, BillingInput::Close);
    assert_eq!(priced(&mut app, 999), load_id);
    // A try that never left keeps it: the first may still go through.
    input(&mut app, BillingInput::Confirm);
    let effects = answer(
        &mut app,
        BillingAnswer::Paid {
            load_id: load_id.clone(),
            went: Went::Unsent("offline".into()),
        },
    );
    let Some(BillingAsk::Quote { load_id: next, .. }) = asked(&effects) else {
        panic!("the price is read again");
    };
    assert_eq!(*next, load_id);
    input(&mut app, BillingInput::Close);
    assert_eq!(priced(&mut app, 999), load_id);
}

/// Settings closed before the answer: a cancellation refused is still told.
#[test]
fn a_cancellation_that_failed_is_told_without_settings() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    input(
        &mut app,
        BillingInput::Ask(BillingQuestion::Cancel("10".into())),
    );
    input(&mut app, BillingInput::ConfirmAsked);
    input(&mut app, BillingInput::Forget);
    answer(
        &mut app,
        BillingAnswer::Canceled {
            subscription: "10".into(),
            went: Went::Refused("no".into()),
        },
    );
    assert_eq!(app.state.notice.as_deref(), Some("no"));
}

#[test]
fn no_method_no_order() {
    let mut app = connected();
    let mut dead = card("7");
    dead.source.invalid = true;
    read(&mut app, vec![dead]);
    assert!(input(&mut app, subscribe()).is_empty());
    assert!(!app.state.billing.ready());
    assert!(input(&mut app, BillingInput::Source("7".into())).is_empty());
    assert!(input(&mut app, BillingInput::Confirm).is_empty());
}

#[test]
fn nothing_changes_offline_in_the_preview_or_while_sharing() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    priced(&mut app, 999);
    input(
        &mut app,
        BillingInput::Ask(BillingQuestion::Cancel("10".into())),
    );
    let tries = |app: &mut Application| {
        for change in [
            BillingInput::Confirm,
            BillingInput::ConfirmAsked,
            BillingInput::MakeDefault("7".into()),
        ] {
            assert!(input(app, change).is_empty());
            assert!(app.state.billing.error.take().is_some());
        }
    };
    app.state.discord_online = false;
    tries(&mut app);
    app.state.discord_online = true;
    app.state.voice.sharing = Some(voice::Sharing {
        phase: voice::SharePhase::Live,
        frames: Arc::new(crate::frames::Frames::create(2, 2).unwrap()),
        viewers: vec![],
        blurred: false,
        showing: Default::default(),
    });
    tries(&mut app);
    assert!(input(&mut app, BillingInput::Address(Some("7".into()))).is_empty());
    assert!(app.state.billing.address.is_none());
    app.state.voice.sharing = None;
    app.state.preview = true;
    tries(&mut app);
}

#[test]
fn cancels_after_asking_and_forgets_with_settings() {
    let mut app = connected();
    read(&mut app, vec![card("7")]);
    input(
        &mut app,
        BillingInput::Ask(BillingQuestion::Cancel("10".into())),
    );
    let effects = input(&mut app, BillingInput::ConfirmAsked);
    assert_eq!(asked(&effects), Some(&BillingAsk::Cancel("10".into())));
    assert!(input(&mut app, BillingInput::ConfirmAsked).is_empty());
    answer(
        &mut app,
        BillingAnswer::Canceled {
            subscription: "10".into(),
            went: Went::Done,
        },
    );
    assert!(app.state.billing.asking.is_none());
    input(&mut app, BillingInput::Forget);
    let billing = &app.state.billing;
    assert!(billing.overview.value.is_none() && !billing.overview.loading);
    // An answer that comes after isn't kept.
    answer(
        &mut app,
        BillingAnswer::Overview(Ok(Box::new(Overview::default()))),
    );
    assert!(app.state.billing.overview.value.is_none());
}
