//! An app's premium button: its store's SKU and the payment methods, the
//! preview's total, and the purchase sent only from the confirmation that
//! follows Buy, once, at that total; a subscription isn't bought here.

use super::*;
use crate::application::{AppPurchaseInput, CheckoutStage};
use crate::chat::{
    AppPurchaseAnswer, AppPurchaseAsk, AppSku, AppSkuKind, AppSkuPrice, PaymentMethod, ShopInvoice,
    ShopOutcome,
};

fn asked(effects: &[Effect]) -> Vec<AppPurchaseAsk> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::AppPurchase(ask))) => {
                Some(ask.clone())
            }
            _ => None,
        })
        .collect()
}

fn sku(kind: AppSkuKind) -> AppSku {
    AppSku {
        id: "5".into(),
        application: "7".into(),
        app_name: "Dicey".into(),
        app_icon: None,
        name: "Dice Pack".into(),
        summary: String::new(),
        kind,
        price: Some(AppSkuPrice {
            amount: 199,
            currency: "eur".into(),
            exponent: 2,
        }),
    }
}

fn method(id: &str, default: bool) -> PaymentMethod {
    PaymentMethod {
        id: id.into(),
        kind: 1,
        brand: Some("visa".into()),
        last_4: Some("4242".into()),
        email: None,
        invalid: false,
        default,
    }
}

fn open(app: &mut Application, kind: AppSkuKind) -> String {
    let effects = app.dispatch(Action::AppPurchase(AppPurchaseInput::Open {
        app: "7".into(),
        sku: "5".into(),
    }));
    assert_eq!(asked(&effects), [AppPurchaseAsk::Load { sku: "5".into() }]);
    let effects = app.apply(Event::AppPurchase(AppPurchaseAnswer::Loaded {
        sku: "5".into(),
        result: Ok(Box::new((
            sku(kind),
            vec![method("paypal", false), method("card", true)],
        ))),
    }));
    let load_id = app.state.app_purchase.as_ref().unwrap().load_id.clone();
    if kind == AppSkuKind::Subscription {
        assert!(asked(&effects).is_empty(), "no price asked");
        return load_id;
    }
    assert_eq!(
        asked(&effects),
        [AppPurchaseAsk::Preview {
            sku: "5".into(),
            source: "card".into(),
            currency: Some("eur".into()),
            load_id: load_id.clone(),
        }],
        "the default method's total"
    );
    app.apply(Event::AppPurchase(AppPurchaseAnswer::Previewed {
        load_id: load_id.clone(),
        source: "card".into(),
        result: Ok(ShopInvoice {
            subtotal: 199,
            tax: 44,
            total: 243,
            currency: "eur".into(),
            tax_inclusive: false,
        }),
    }));
    load_id
}

#[test]
fn an_app_purchase_goes_once_and_only_from_its_confirmation() {
    let mut app = discord_server();
    let load_id = open(&mut app, AppSkuKind::Durable);
    // Confirm before Buy sends nothing.
    assert!(
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Confirm))
            .is_empty()
    );
    // Buy only shows the confirmation.
    assert!(
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Buy))
            .is_empty()
    );
    assert!(app.state.app_purchase.as_ref().unwrap().confirming);
    let effects = app.dispatch(Action::AppPurchase(AppPurchaseInput::Confirm));
    match asked(&effects).as_slice() {
        [AppPurchaseAsk::Buy(bought)] => {
            assert_eq!((bought.amount, bought.currency.as_str()), (243, "eur"));
            assert_eq!(bought.source, "card");
            assert_eq!(bought.load_id, load_id);
        }
        other => panic!("{other:?}"),
    }
    // A second Confirm while it's sent sends nothing more, and the dialog
    // stays.
    assert!(
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Confirm))
            .is_empty()
    );
    app.dispatch(Action::AppPurchase(AppPurchaseInput::Close));
    assert!(app.state.app_purchase.is_some());
    app.apply(Event::AppPurchase(AppPurchaseAnswer::Bought {
        load_id,
        outcome: ShopOutcome::Done { gift_code: None },
    }));
    assert_eq!(
        app.state.app_purchase.as_ref().unwrap().stage,
        CheckoutStage::Done { gift_code: None }
    );
}

/// One that may have gone through keeps its id until Discord's own answer:
/// looked at and closed again, it was forgotten, and a third try charged
/// again.
#[test]
fn an_unanswered_app_purchase_keeps_its_id_until_discord_answers() {
    let mut app = discord_server();
    let answer = |app: &mut Application, load_id: &str, outcome| {
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Buy));
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Confirm));
        app.apply(Event::AppPurchase(AppPurchaseAnswer::Bought {
            load_id: load_id.into(),
            outcome,
        }));
    };
    let stage = |app: &Application| app.state.app_purchase.as_ref().unwrap().stage.clone();
    let id = open(&mut app, AppSkuKind::Consumable);
    answer(&mut app, &id, ShopOutcome::Unsure("no answer".into()));
    for _ in 0..2 {
        app.dispatch(Action::AppPurchase(AppPurchaseInput::Close));
        assert_eq!(open(&mut app, AppSkuKind::Consumable), id);
        assert!(matches!(
            stage(&app),
            CheckoutStage::Failed { unsure: true, .. }
        ));
    }
    // A retry that never went says nothing of the first.
    answer(&mut app, &id, ShopOutcome::Unsent("offline".into()));
    assert_eq!(app.state.app_purchase.as_ref().unwrap().load_id, id);
    assert!(matches!(
        stage(&app),
        CheckoutStage::Failed { unsure: true, .. }
    ));
    // Discord's own refusal does: a next one is new.
    answer(&mut app, &id, ShopOutcome::Refused("declined".into()));
    assert!(matches!(
        stage(&app),
        CheckoutStage::Failed { unsure: false, .. }
    ));
    app.dispatch(Action::AppPurchase(AppPurchaseInput::Close));
    assert_ne!(open(&mut app, AppSkuKind::Consumable), id);
}

#[test]
fn a_subscription_isnt_bought_here() {
    let mut app = discord_server();
    open(&mut app, AppSkuKind::Subscription);
    assert!(!app.state.app_purchase.as_ref().unwrap().ready());
    app.dispatch(Action::AppPurchase(AppPurchaseInput::Buy));
    assert!(!app.state.app_purchase.as_ref().unwrap().confirming);
    assert!(asked(&app.dispatch(Action::AppPurchase(AppPurchaseInput::Confirm))).is_empty());
    let page = app.dispatch(Action::AppPurchase(AppPurchaseInput::OpenPage));
    assert!(matches!(
        page.as_slice(),
        [Effect::OpenPage(url)] if url == "https://discord.com/application-directory/7/store/5"
    ));
}
