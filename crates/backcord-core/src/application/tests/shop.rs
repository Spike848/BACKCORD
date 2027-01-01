//! Discord's Shop: the catalog read as the screen opens, searched,
//! filtered and sorted; and a checkout that sends a purchase only from Buy,
//! once, at the total Discord's preview said.

use super::*;
use crate::application::{CheckoutStage, ShopFilter, ShopInput, ShopPay, ShopSort};
use crate::chat::{
    Collectible, CollectibleKind, PaymentMethod, ShopAnswer, ShopAsk, ShopCatalog, ShopCategory,
    ShopInvoice, ShopKind, ShopOutcome, ShopPrice, ShopProduct, ShopPurchase, ShopTier,
    ShopVariant,
};

fn input(app: &mut Application, input: ShopInput) -> Vec<Effect> {
    app.dispatch(Action::Shop(input))
}

fn asked(effects: &[Effect]) -> Option<&ShopAsk> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::Shop(ask))) => Some(ask),
        _ => None,
    })
}

fn product(sku: &str, kind: ShopKind, name: &str, euros: u64, orbs: Option<u64>) -> ShopProduct {
    let item = match kind {
        ShopKind::Decoration => Some(CollectibleKind::Decoration),
        ShopKind::Nameplate => Some(CollectibleKind::Nameplate),
        _ => None,
    };
    ShopProduct {
        sku: sku.into(),
        kind,
        name: name.into(),
        summary: String::new(),
        items: item
            .map(|kind| Collectible {
                kind,
                sku: sku.into(),
                product: sku.into(),
                name: name.into(),
                picture: None,
                frame: Vec::new(),
                effect: None,
            })
            .into_iter()
            .collect(),
        picture: None,
        animated: None,
        standard: ShopTier {
            money: Some(ShopPrice {
                amount: euros,
                currency: "eur".into(),
                exponent: 2,
            }),
            orbs,
            by_source: Vec::new(),
        },
        nitro: None,
        nitro_only: false,
        ends: None,
        variant: None,
    }
}

fn catalog() -> ShopCatalog {
    let category = |sku: &str, name: &str, products| ShopCategory {
        sku: sku.into(),
        name: name.into(),
        summary: String::new(),
        orbs_only: false,
        ends: None,
        banner: None,
        products,
    };
    let method = |id: &str, invalid: bool| PaymentMethod {
        id: id.into(),
        kind: 1,
        brand: Some("visa".into()),
        last_4: Some("4242".into()),
        email: None,
        invalid,
        default: false,
    };
    ShopCatalog {
        categories: vec![
            category(
                "1",
                "Ghostly",
                vec![
                    product("11", ShopKind::Decoration, "Ghost", 599, Some(1200)),
                    product("12", ShopKind::Nameplate, "Bonsai", 499, None),
                ],
            ),
            category(
                "2",
                "Sparkles",
                vec![
                    product("21", ShopKind::Bundle, "Glitter", 899, None),
                    product("22", ShopKind::Decoration, "Wisp", 299, Some(500)),
                ],
            ),
        ],
        owned: ["22".to_owned()].into_iter().collect(),
        orbs: Some(1000),
        sources: vec![method("90", true), method("91", false)],
    }
}

/// The Shop open, its catalog come.
fn shop() -> Application {
    let mut app = connected();
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    assert_eq!(asked(&effects), Some(&ShopAsk::Load));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog()))));
    app
}

fn invoice(total: i64) -> ShopInvoice {
    ShopInvoice {
        subtotal: total - 100,
        tax: 100,
        total,
        currency: "eur".into(),
        tax_inclusive: false,
    }
}

/// Every colour of one thing had a card of its own: a group shows one, the
/// first, else the one chosen by its swatch, which the details follow; a
/// swatch never touches a checkout, nor buys.
#[test]
fn a_group_of_variants_shows_one_card_and_its_swatch_changes_it() {
    let mut app = shop();
    let groups = |app: &Application| -> Vec<Vec<String>> {
        let sections = app.state.shop.sections(false);
        sections
            .iter()
            .map(|section| section.products.iter().map(|it| it.sku.clone()).collect())
            .collect()
    };
    let found = app.state.shop.catalog.value.as_mut().unwrap();
    for (sku, label) in [("31", "Red"), ("32", "Blue")] {
        found.categories[0].products.push(ShopProduct {
            variant: Some(ShopVariant {
                base: "30".into(),
                label: label.into(),
                colour: Some(0x00FF_0000),
            }),
            ..product(sku, ShopKind::Decoration, "Bat", 199, None)
        });
    }
    assert_eq!(groups(&app)[0], ["11", "12", "31"]);
    let catalog = app.state.shop.catalog.value.as_ref().unwrap();
    let (_, red) = catalog.product("31").unwrap();
    assert_eq!(catalog.variants(red).len(), 2);
    let (_, alone) = catalog.product("11").unwrap();
    assert!(catalog.variants(alone).is_empty());
    input(&mut app, ShopInput::Details(Some("31".into())));
    let effects = input(&mut app, ShopInput::Variant("32".into()));
    assert_eq!(asked(&effects), None);
    assert_eq!(groups(&app)[0], ["11", "12", "32"], "in the same place");
    assert_eq!(app.state.shop.details.as_deref(), Some("32"));
    // By price they're one as well, and a search finds one by its word.
    input(&mut app, ShopInput::Sort(ShopSort::PriceLow));
    assert_eq!(groups(&app)[0][0], "32");
    input(&mut app, ShopInput::Search("red".into()));
    assert_eq!(groups(&app), [["31"]]);
    // With a checkout open, what it sells stays what it was opened for.
    previewed(&mut app, "32", false, 199);
    input(&mut app, ShopInput::Variant("31".into()));
    assert_eq!(app.state.shop.checkout.as_ref().unwrap().sku, "32");
    assert_eq!(app.state.shop.details, None, "the checkout took its place");
}

#[test]
fn an_unsure_purchase_opened_again_is_the_same_one() {
    let mut app = shop();
    let id = previewed(&mut app, "12", false, 609);
    input(&mut app, ShopInput::Buy);
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: id.clone(),
        outcome: ShopOutcome::Unsure("no answer".into()),
    }));
    input(&mut app, ShopInput::CloseCheckout);
    assert_eq!(previewed(&mut app, "12", false, 609), id);
}

/// Discord out of reach on a retry says nothing of the try before it: taken
/// as a refusal, it gave the checkout a new id, which charged twice.
#[test]
fn only_discords_own_refusal_makes_a_retry_a_new_purchase() {
    let mut app = shop();
    let answer = |app: &mut Application, load_id: &str, outcome| {
        input(app, ShopInput::Buy);
        app.apply(Event::Shop(ShopAnswer::Bought {
            load_id: load_id.into(),
            outcome,
        }));
    };
    let id = previewed(&mut app, "12", false, 609);
    // Never sent, with none before it: nothing to check on.
    answer(&mut app, &id, ShopOutcome::Unsent("offline".into()));
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert!(matches!(
        checkout.stage,
        CheckoutStage::Failed { unsure: false, .. }
    ));
    answer(&mut app, &id, ShopOutcome::Unsure("no answer".into()));
    answer(&mut app, &id, ShopOutcome::Unsent("offline".into()));
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert_eq!(checkout.load_id, id);
    assert!(matches!(
        checkout.stage,
        CheckoutStage::Failed { unsure: true, .. }
    ));
    // Kept closed, whatever else is left unanswered meanwhile.
    input(&mut app, ShopInput::CloseCheckout);
    let other = previewed(&mut app, "21", false, 999);
    answer(&mut app, &other, ShopOutcome::Unsure("no answer".into()));
    input(&mut app, ShopInput::CloseCheckout);
    assert_eq!(previewed(&mut app, "12", false, 609), id);
    // Discord's own refusal is the last word on that id: a fresh one.
    answer(&mut app, &id, ShopOutcome::Refused("declined".into()));
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert_ne!(checkout.load_id, id);
    assert!(matches!(
        checkout.stage,
        CheckoutStage::Failed { unsure: false, .. }
    ));
    input(&mut app, ShopInput::CloseCheckout);
    assert_ne!(previewed(&mut app, "12", false, 609), id);
}

/// The bank's step may still be finished in the browser after the checkout
/// closes: bought again, it's the same purchase.
#[test]
fn a_payment_left_at_the_bank_opens_again_as_the_same_one() {
    let mut app = shop();
    let id = previewed(&mut app, "12", false, 609);
    input(&mut app, ShopInput::Buy);
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: id.clone(),
        outcome: ShopOutcome::Authenticate { url: None },
    }));
    input(&mut app, ShopInput::CloseCheckout);
    assert_eq!(previewed(&mut app, "12", false, 609), id);
    assert!(matches!(
        app.state.shop.checkout.as_ref().unwrap().stage,
        CheckoutStage::Failed { unsure: true, .. }
    ));
    assert!(matches!(
        asked(&input(&mut app, ShopInput::Buy)),
        Some(ShopAsk::Buy(again)) if again.load_id == id
    ));
}

/// The details show Claim with Orbs for a price only Nitro has; its checkout
/// didn't open.
#[test]
fn an_orbs_price_only_nitro_has_opens_its_checkout() {
    let mut app = super::security::linked(true);
    let mut catalog = catalog();
    let bonsai = &mut catalog.categories[0].products[1];
    bonsai.nitro = Some(ShopTier {
        orbs: Some(800),
        ..bonsai.standard.clone()
    });
    app.state.shop.catalog.value = Some(catalog);
    let claim = || ShopInput::Checkout {
        sku: "12".into(),
        pay: ShopPay::Orbs,
        gift: false,
    };
    input(&mut app, claim());
    assert!(app.state.shop.checkout.is_none(), "not without Nitro");
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account.as_mut().unwrap().premium_type = 2;
    app.apply(discord_event(snapshot));
    input(&mut app, claim());
    assert!(matches!(
        asked(&input(&mut app, ShopInput::Buy)),
        Some(ShopAsk::Redeem { sku, .. }) if sku == "12"
    ));
}

/// Orbs a quest just gave can be spent in the Shop at once: it kept the old
/// balance until its catalog was read again.
#[test]
fn a_new_orbs_balance_reaches_the_shop() {
    let mut app = shop();
    // Ghost costs 1200 Orbs; Alice has 1000.
    input(
        &mut app,
        ShopInput::Checkout {
            sku: "11".into(),
            pay: ShopPay::Orbs,
            gift: false,
        },
    );
    assert!(input(&mut app, ShopInput::Buy).is_empty());
    app.apply(Event::Quests(crate::quests::QuestAnswer::Orbs(Ok(1500))));
    assert!(matches!(
        asked(&input(&mut app, ShopInput::Buy)),
        Some(ShopAsk::Redeem { .. })
    ));
}

/// A checkout for `sku` with money, its preview answered with `total`.
fn previewed(app: &mut Application, sku: &str, gift: bool, total: i64) -> String {
    let effects = input(
        app,
        ShopInput::Checkout {
            sku: sku.into(),
            pay: ShopPay::Money,
            gift,
        },
    );
    let Some(ShopAsk::Preview {
        source,
        load_id,
        currency,
        gift: previewed_gift,
        ..
    }) = asked(&effects).cloned()
    else {
        panic!("a checkout asks the price");
    };
    assert_eq!(source, "91", "the first method Discord can charge");
    assert_eq!(currency.as_deref(), Some("eur"));
    assert_eq!(previewed_gift, gift);
    app.apply(Event::Shop(ShopAnswer::Previewed {
        load_id: load_id.clone(),
        source,
        result: Ok(invoice(total)),
    }));
    load_id
}

/// A purchase and the catalog under way as the backend starts again get no
/// answer: the checkout, which can't close while it's sent, closes, and the
/// catalog is asked for again.
#[test]
fn a_backend_starting_again_ends_what_the_shop_waited_for() {
    let mut app = shop();
    previewed(&mut app, "11", false, 599);
    input(&mut app, ShopInput::Buy);
    input(&mut app, ShopInput::Reload);
    assert!(app.state.shop.catalog.loading);
    app.apply(Event::Restarting("Tries again in 2 s.".into()));
    let stage = &app.state.shop.checkout.as_ref().unwrap().stage;
    assert!(matches!(stage, CheckoutStage::Failed { unsure: true, .. }));
    input(&mut app, ShopInput::CloseCheckout);
    assert!(app.state.shop.checkout.is_none());
    let effects = input(&mut app, ShopInput::Reload);
    assert_eq!(asked(&effects), Some(&ShopAsk::Load));
}

#[test]
fn opening_the_shop_reads_its_catalog_once_while_fresh() {
    let mut app = shop();
    assert_eq!(app.state.dm_screen, Some(DmScreen::Shop));
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    assert_eq!(asked(&effects), None, "still fresh");
    assert_eq!(
        asked(&input(&mut app, ShopInput::Reload)),
        Some(&ShopAsk::Load)
    );
    assert_eq!(
        asked(&input(&mut app, ShopInput::Reload)),
        None,
        "one at a time"
    );
}

#[test]
fn search_filter_and_sort_choose_what_shows() {
    let mut app = shop();
    let names = |app: &Application| -> Vec<Vec<String>> {
        app.state
            .shop
            .sections(false)
            .iter()
            .map(|section| section.products.iter().map(|p| p.name.clone()).collect())
            .collect()
    };
    assert_eq!(
        names(&app),
        [vec!["Ghost", "Bonsai"], vec!["Glitter", "Wisp"]]
    );
    input(&mut app, ShopInput::Filter(ShopFilter::Decorations));
    assert_eq!(names(&app), [vec!["Ghost"], vec!["Wisp"]]);
    input(&mut app, ShopInput::Filter(ShopFilter::Orbs));
    assert_eq!(names(&app), [vec!["Ghost"], vec!["Wisp"]]);
    input(&mut app, ShopInput::Filter(ShopFilter::All));
    input(&mut app, ShopInput::Search("BON".into()));
    assert_eq!(names(&app), [vec!["Bonsai"]], "by name or category");
    // A search in letters no ASCII name has finds none of them.
    input(&mut app, ShopInput::Search("bonsaï".into()));
    assert!(names(&app).is_empty());
    input(&mut app, ShopInput::Search("sparkles".into()));
    assert_eq!(names(&app), [vec!["Glitter", "Wisp"]]);
    input(&mut app, ShopInput::Search(String::new()));
    input(&mut app, ShopInput::Sort(ShopSort::PriceLow));
    assert_eq!(names(&app), [vec!["Wisp", "Bonsai", "Ghost", "Glitter"]]);
    input(&mut app, ShopInput::Sort(ShopSort::PriceHigh));
    assert_eq!(names(&app), [vec!["Glitter", "Ghost", "Bonsai", "Wisp"]]);
}

#[test]
fn buy_sends_one_purchase_at_the_previews_total() {
    let mut app = shop();
    let effects = input(
        &mut app,
        ShopInput::Checkout {
            sku: "11".into(),
            pay: ShopPay::Money,
            gift: false,
        },
    );
    assert!(matches!(asked(&effects), Some(ShopAsk::Preview { .. })));
    assert!(
        asked(&input(&mut app, ShopInput::Buy)).is_none(),
        "nothing before the price is known"
    );
    let load_id = app.state.shop.checkout.as_ref().unwrap().load_id.clone();
    app.apply(Event::Shop(ShopAnswer::Previewed {
        load_id: load_id.clone(),
        source: "91".into(),
        result: Ok(invoice(731)),
    }));
    let effects = input(&mut app, ShopInput::Buy);
    assert_eq!(
        asked(&effects),
        Some(&ShopAsk::Buy(Box::new(ShopPurchase {
            sku: "11".into(),
            source: "91".into(),
            amount: 731,
            currency: "eur".into(),
            gift_to: None,
            load_id: load_id.clone(),
        })))
    );
    assert!(
        input(&mut app, ShopInput::Buy).is_empty(),
        "one per click, once"
    );
    assert!(input(&mut app, ShopInput::CloseCheckout).is_empty());
    assert!(
        app.state.shop.checkout.is_some(),
        "it stays while Discord answers"
    );
    let effects = app.apply(Event::Shop(ShopAnswer::Bought {
        load_id,
        outcome: ShopOutcome::Done { gift_code: None },
    }));
    assert_eq!(
        app.state.shop.checkout.as_ref().unwrap().stage,
        CheckoutStage::Done { gift_code: None }
    );
    assert_eq!(
        asked(&effects),
        Some(&ShopAsk::Load),
        "what's owned changed"
    );
}

#[test]
fn an_answer_decides_whether_a_next_buy_is_a_new_purchase() {
    let mut app = shop();
    let first = previewed(&mut app, "12", false, 609);
    input(&mut app, ShopInput::Buy);
    // Refused: nothing charged, so a new checkout id and a new price.
    let effects = app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: first.clone(),
        outcome: ShopOutcome::Refused("The price changed".into()),
    }));
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert_ne!(checkout.load_id, first);
    assert!(matches!(asked(&effects), Some(ShopAsk::Preview { .. })));
    let second = checkout.load_id.clone();
    app.apply(Event::Shop(ShopAnswer::Previewed {
        load_id: second.clone(),
        source: "91".into(),
        result: Ok(invoice(619)),
    }));
    input(&mut app, ShopInput::Buy);
    // No answer: the same id goes again, so Discord charges once at most.
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: second.clone(),
        outcome: ShopOutcome::Unsure("Can't reach Discord.".into()),
    }));
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert_eq!(checkout.load_id, second);
    assert!(matches!(
        checkout.stage,
        CheckoutStage::Failed { unsure: true, .. }
    ));
    let Some(ShopAsk::Buy(again)) = asked(&input(&mut app, ShopInput::Buy)).cloned() else {
        panic!("Buy again");
    };
    assert_eq!(
        (again.load_id.as_str(), again.amount),
        (second.as_str(), 619)
    );
}

#[test]
fn a_payment_the_bank_must_confirm_opens_discords_page() {
    let mut app = shop();
    let load_id = previewed(&mut app, "11", false, 731);
    input(&mut app, ShopInput::Buy);
    let effects = app.apply(Event::Shop(ShopAnswer::Bought {
        load_id,
        outcome: ShopOutcome::Authenticate { url: None },
    }));
    assert!(matches!(effects.as_slice(), [Effect::OpenPage(page)] if page == BILLING_PAGE));
    assert!(
        input(&mut app, ShopInput::Buy).is_empty(),
        "no second payment"
    );
    assert!(matches!(
        input(&mut app, ShopInput::Authenticate).as_slice(),
        [Effect::OpenPage(_)]
    ));
    let effects = app.apply(Event::Shop(ShopAnswer::Captcha(
        "http://127.0.0.1:1/c".into(),
    )));
    assert!(matches!(effects.as_slice(), [Effect::OpenPage(page)] if page.ends_with("/c")));
}

#[test]
fn orbs_claim_only_what_the_balance_covers() {
    let mut app = shop();
    // Ghost costs 1200 Orbs; Alice has 1000.
    input(
        &mut app,
        ShopInput::Checkout {
            sku: "11".into(),
            pay: ShopPay::Orbs,
            gift: false,
        },
    );
    assert!(input(&mut app, ShopInput::Buy).is_empty());
    input(&mut app, ShopInput::CloseCheckout);
    // Bonsai has no Orbs price.
    input(
        &mut app,
        ShopInput::Checkout {
            sku: "12".into(),
            pay: ShopPay::Orbs,
            gift: false,
        },
    );
    assert!(app.state.shop.checkout.is_none());
    if let Some(catalog) = app.state.shop.catalog.value.as_mut() {
        catalog.orbs = Some(1500);
    }
    input(
        &mut app,
        ShopInput::Checkout {
            sku: "11".into(),
            pay: ShopPay::Orbs,
            gift: false,
        },
    );
    let checkout_id = app.state.shop.checkout.as_ref().unwrap().load_id.clone();
    assert_eq!(
        asked(&input(&mut app, ShopInput::Buy)),
        Some(&ShopAsk::Redeem {
            sku: "11".into(),
            checkout_id: checkout_id.clone(),
        })
    );
    assert!(input(&mut app, ShopInput::Buy).is_empty());
    let effects = app.apply(Event::Shop(ShopAnswer::Redeemed {
        checkout_id,
        outcome: ShopOutcome::Done { gift_code: None },
    }));
    assert_eq!(asked(&effects), Some(&ShopAsk::Load), "the Orbs changed");
}

#[test]
fn a_gift_goes_to_a_friend_discord_says_may_have_it() {
    let mut app = shop();
    // An item this account owns may still be given; with Orbs it can't.
    input(
        &mut app,
        ShopInput::Checkout {
            sku: "22".into(),
            pay: ShopPay::Orbs,
            gift: true,
        },
    );
    assert!(app.state.shop.checkout.is_none());
    let load_id = previewed(&mut app, "22", true, 399);
    assert!(input(&mut app, ShopInput::Buy).is_empty(), "no friend yet");
    let effects = input(&mut app, ShopInput::GiftTo("2".into()));
    assert_eq!(
        asked(&effects),
        Some(&ShopAsk::GiftCheck {
            recipient: "2".into(),
            sku: "22".into(),
        })
    );
    app.apply(Event::Shop(ShopAnswer::GiftChecked {
        recipient: "2".into(),
        sku: "22".into(),
        result: Ok(false),
    }));
    assert!(
        input(&mut app, ShopInput::Buy).is_empty(),
        "they may not have it"
    );
    input(&mut app, ShopInput::GiftTo("3".into()));
    app.apply(Event::Shop(ShopAnswer::GiftChecked {
        recipient: "3".into(),
        sku: "22".into(),
        result: Ok(true),
    }));
    let Some(ShopAsk::Buy(purchase)) = asked(&input(&mut app, ShopInput::Buy)).cloned() else {
        panic!("a gift is bought");
    };
    assert_eq!(purchase.gift_to.as_deref(), Some("3"));
    let effects = app.apply(Event::Shop(ShopAnswer::Bought {
        load_id,
        outcome: ShopOutcome::Done {
            gift_code: Some("abc".into()),
        },
    }));
    assert!(asked(&effects).is_none(), "nothing new is this account's");
}

/// A gift that may have gone through is that friend's alone: the next one's
/// went with its id, which Discord answers as the first and sends nobody
/// else.
#[test]
fn a_gift_left_unanswered_isnt_the_next_friends() {
    let mut app = shop();
    // Chooses a friend, whom Discord lets have it, and the id its price was
    // asked again with, if it was.
    let choose = |app: &mut Application, friend: &str| {
        let effects = input(app, ShopInput::GiftTo(friend.into()));
        let priced = effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Shop(ShopAsk::Preview {
                load_id,
                source,
                ..
            }))) => Some((load_id.clone(), source.clone())),
            _ => None,
        });
        if let Some((load_id, source)) = priced {
            app.apply(Event::Shop(ShopAnswer::Previewed {
                load_id,
                source,
                result: Ok(invoice(399)),
            }));
        }
        app.apply(Event::Shop(ShopAnswer::GiftChecked {
            recipient: friend.into(),
            sku: "22".into(),
            result: Ok(true),
        }));
    };
    let buy = |app: &mut Application| match asked(&input(app, ShopInput::Buy)) {
        Some(ShopAsk::Buy(purchase)) => (
            purchase.gift_to.clone().expect("a friend"),
            purchase.load_id.clone(),
        ),
        _ => panic!("a gift is bought"),
    };
    let first = previewed(&mut app, "22", true, 399);
    choose(&mut app, "3");
    assert_eq!(buy(&mut app), ("3".to_owned(), first.clone()));
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: first.clone(),
        outcome: ShopOutcome::Authenticate { url: None },
    }));
    input(&mut app, ShopInput::CloseCheckout);
    assert_eq!(previewed(&mut app, "22", true, 399), first);
    // Another friend's is another purchase, with nothing to check on.
    choose(&mut app, "2");
    let checkout = app.state.shop.checkout.as_ref().unwrap();
    assert_eq!(checkout.stage, CheckoutStage::Review);
    assert_ne!(checkout.load_id, first);
    // The first friend's is still the one that may have gone through.
    choose(&mut app, "3");
    assert!(matches!(
        app.state.shop.checkout.as_ref().unwrap().stage,
        CheckoutStage::Failed { unsure: true, .. }
    ));
    assert_eq!(buy(&mut app), ("3".to_owned(), first.clone()));
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id: first.clone(),
        outcome: ShopOutcome::Unsure("no answer".into()),
    }));
    choose(&mut app, "2");
    let (friend, second) = buy(&mut app);
    assert_eq!(friend, "2");
    assert_ne!(second, first);
}

#[test]
fn a_bundle_just_bought_opens_the_editor_without_its_checkout() {
    let mut app = shop();
    let load_id = previewed(&mut app, "21", false, 899);
    input(&mut app, ShopInput::Buy);
    app.apply(Event::Shop(ShopAnswer::Bought {
        load_id,
        outcome: ShopOutcome::Done { gift_code: None },
    }));
    let mut catalog = catalog();
    catalog.owned.insert("21".to_owned());
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog))));
    input(&mut app, ShopInput::Use("21".into()));
    assert!(app.state.shop.checkout.is_none());
}

#[test]
fn an_owned_item_is_put_on_from_the_shop() {
    let mut app = shop();
    assert!(
        input(&mut app, ShopInput::Use("11".into())).is_empty(),
        "not owned"
    );
    let effects = input(&mut app, ShopInput::Use("22".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Wear {
            kind: CollectibleKind::Decoration,
            sku: Some(sku),
        }))] if sku == "22"
    ));
    app.apply(Event::Worn {
        kind: CollectibleKind::Decoration,
        result: Ok(()),
    });
    assert!(app.state.shop.used);
    assert_eq!(app.state.shop.using, None);
}

/// Discord says nothing of an effect put on, so the account's card went on
/// showing the one before: it's read again. A decoration comes with an event
/// of its own.
#[test]
fn an_effect_put_on_from_the_shop_has_the_accounts_card_read_again() {
    let mut app = shop();
    app.state.discord_user = Some("1".into());
    app.state.account_profile = Some(Default::default());
    let mut worn = |kind, result| {
        let effects = app.apply(Event::Worn { kind, result });
        let mine = |effect: &&Effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::Profile { user, .. }))
                    if user == "1"
            )
        };
        effects.iter().filter(mine).count()
    };
    assert_eq!(worn(CollectibleKind::Decoration, Ok(())), 0);
    assert_eq!(worn(CollectibleKind::Effect, Err("no".into())), 0);
    assert_eq!(worn(CollectibleKind::Effect, Ok(())), 1);
}

/// What a catalog read ahead asks the disk cache for.
fn prefetched(effects: &[Effect]) -> Option<&[String]> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::PrefetchPictures(urls))) => {
            Some(urls.as_slice())
        }
        _ => None,
    })
}

/// The catalog without what the account owns, its Orbs or how it pays, as
/// the backend reads it ahead, with a picture for each product.
fn kept_catalog(products: usize) -> ShopCatalog {
    let mut found = catalog();
    found.owned.clear();
    found.orbs = None;
    found.sources.clear();
    found.categories[1].products.extend(
        (0..products)
            .map(|index| product(&format!("9{index}"), ShopKind::Decoration, "More", 99, None)),
    );
    for product in found
        .categories
        .iter_mut()
        .flat_map(|category| &mut category.products)
    {
        if let Some(item) = product.items.first_mut() {
            item.picture = Some(format!("{}.png", product.sku));
        }
    }
    found
}

/// A wishlist's item clicked before the Shop has read its catalog: its
/// details open as the catalog comes, and one it lacks is said not to be
/// sold; never once the Shop was left.
#[test]
fn an_item_opened_from_elsewhere_shows_once_the_catalog_has_it() {
    let mut app = connected();
    let effects = input(&mut app, ShopInput::Open("12".into()));
    assert_eq!(asked(&effects), Some(&ShopAsk::Load));
    assert_eq!(app.state.dm_screen, Some(DmScreen::Shop));
    assert_eq!(app.state.shop.details, None);
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog()))));
    assert_eq!(app.state.shop.details.as_deref(), Some("12"));
    // With the catalog there, at once; one it lacks opens nothing.
    input(&mut app, ShopInput::Open("21".into()));
    assert_eq!(app.state.shop.details.as_deref(), Some("21"));
    input(&mut app, ShopInput::Details(None));
    input(&mut app, ShopInput::Open("404".into()));
    assert_eq!(app.state.shop.details, None);
    assert!(app.state.shop.not_sold);
    input(&mut app, ShopInput::Filter(ShopFilter::Bundles));
    assert!(!app.state.shop.not_sold, "until something else is done");

    let mut app = connected();
    input(&mut app, ShopInput::Open("12".into()));
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog()))));
    assert_eq!(app.state.shop.details, None, "the Shop was left");
}

#[test]
fn a_wishlists_pictures_stay_while_its_tiles_show_them() {
    let mut app = connected();
    let url = "https://cdn.discordapp.com/wish.png";
    input(&mut app, ShopInput::Wished(vec![url.into()]));
    assert!(app.state.shop.pictures(false).any(|kept| kept == url));
    app.state.pictures.insert(url.into(), Default::default());
    input(&mut app, ShopInput::Wished(vec![url.into()]));
    assert!(app.state.pictures.contains_key(url));
    input(&mut app, ShopInput::Wished(Vec::new()));
    assert!(!app.state.pictures.contains_key(url), "gone with its tile");
}

#[test]
fn the_catalog_read_ahead_shows_at_once_and_warms_the_first_pictures() {
    let mut app = connected();
    app.state.shop.precached = false;
    assert_eq!(asked(&app.precache_shop()), Some(&ShopAsk::Precache));
    assert_eq!(asked(&app.precache_shop()), None, "once a session");
    // It comes while the Shop is closed: the first screens' pictures go to
    // the disk cache, in Discord's order, and none into memory.
    let effects = app.apply(Event::Shop(ShopAnswer::Kept(kept_catalog(60))));
    let urls = prefetched(&effects).expect("pictures fetched ahead");
    assert_eq!(urls.len(), crate::application::shop::PRECACHED_PICTURES);
    assert_eq!(&urls[..3], ["11.png", "12.png", "22.png"]);
    assert!(!app.state.pictures.contains_key("11.png"));
    assert!(!app.picture_requested("11.png"));
    // The Shop opens on it at once, and reads what the account owns.
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    assert_eq!(asked(&effects), Some(&ShopAsk::Load), "the account's own");
    assert!(
        !app.state.shop.sections(false).is_empty(),
        "shown meanwhile"
    );
    // What it read replaces it; a later one read ahead doesn't.
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog()))));
    let effects = app.apply(Event::Shop(ShopAnswer::Kept(kept_catalog(1))));
    assert_eq!(prefetched(&effects), None);
    let shown = app.state.shop.catalog.value.as_ref().unwrap();
    assert_eq!(shown.orbs, Some(1000), "the Shop's own read stays");
    assert!(shown.product("90").is_none());
    // Opened again while fresh, it asks nothing.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    assert_eq!(asked(&effects), None);
}

/// The Shop asked Discord for its catalog again as it opened, though it had
/// just been read ahead: now only for what's the account's, until that
/// catalog is as old as one the Shop read itself may get.
#[test]
fn a_catalog_just_read_ahead_isnt_asked_for_again_as_the_shop_opens() {
    let open = |app: &mut Application| {
        let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
        asked(&effects).cloned()
    };
    let account = || {
        Event::Shop(ShopAnswer::Account(Ok(ShopCatalog {
            categories: Vec::new(),
            ..catalog()
        })))
    };
    let mut app = connected();
    app.apply(Event::Shop(ShopAnswer::Ahead(kept_catalog(0))));
    assert_eq!(open(&mut app), Some(ShopAsk::Account));
    assert!(app.state.shop.catalog.loading, "said as the whole read is");
    app.apply(account());
    let shop = &app.state.shop;
    let shown = shop.catalog.value.as_ref().unwrap();
    assert_eq!(shown.categories, kept_catalog(0).categories, "they stay");
    assert!(shown.owns(shown.product("22").unwrap().1));
    assert_eq!(shown.orbs, Some(1000));
    assert_eq!(shown.sources, catalog().sources);
    assert!(!shop.catalog.loading && shop.catalog.error.is_none());
    // Fresh as the catalog is, from when that came.
    assert_eq!(shop.loaded_at, shop.ahead_at);
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert_eq!(open(&mut app), None);
    // Its Refresh reads everything.
    assert_eq!(
        asked(&input(&mut app, ShopInput::Reload)),
        Some(&ShopAsk::Load)
    );

    // Older than the Shop's own may get.
    let mut app = connected();
    app.apply(Event::Shop(ShopAnswer::Ahead(kept_catalog(0))));
    app.state.shop.ahead_at -= 5 * 60 * 1000 + 1;
    assert_eq!(open(&mut app), Some(ShopAsk::Load));

    // What the disk has may be another account's, whatever came before it.
    let mut app = connected();
    app.apply(Event::Shop(ShopAnswer::Ahead(kept_catalog(0))));
    app.apply(Event::Shop(ShopAnswer::Kept(kept_catalog(0))));
    assert_eq!(open(&mut app), Some(ShopAsk::Load));

    // Discord doesn't answer: the cards stay, it's said, and it's asked for
    // again the next time.
    let mut app = connected();
    app.apply(Event::Shop(ShopAnswer::Ahead(kept_catalog(0))));
    open(&mut app);
    app.apply(Event::Shop(ShopAnswer::Account(Err("offline".into()))));
    let shop = &app.state.shop;
    assert_eq!(shop.catalog.error.as_deref(), Some("offline"));
    assert!(!shop.catalog.loading && !shop.sections(false).is_empty());
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert_eq!(open(&mut app), Some(ShopAsk::Account));
}

#[test]
fn nothing_is_read_ahead_once_the_shop_has_its_catalog_nor_in_the_preview() {
    let mut app = shop();
    app.state.shop.precached = false;
    assert_eq!(asked(&app.precache_shop()), None);
    let mut app = connected();
    app.state.shop.precached = false;
    app.state.preview = true;
    assert_eq!(asked(&app.precache_shop()), None);
}

#[test]
fn a_product_plays_the_moving_version_of_its_preview() {
    let cdn = "https://cdn.discordapp.com/media/v1/collectibles-shop";
    let with_item = |kind: ShopKind, item: CollectibleKind, picture: &str| {
        let mut found = product("1", kind, "Thing", 99, None);
        found.items = vec![Collectible {
            kind: item,
            sku: "1".into(),
            product: "1".into(),
            name: "Thing".into(),
            picture: Some(picture.into()),
            frame: Vec::new(),
            effect: None,
        }];
        found
    };
    let decoration = with_item(
        ShopKind::Decoration,
        CollectibleKind::Decoration,
        &format!("{cdn}/1/static"),
    );
    assert_eq!(
        decoration.moving_picture(),
        Some(format!("{cdn}/1/animated"))
    );
    let preset = with_item(
        ShopKind::Decoration,
        CollectibleKind::Decoration,
        "https://cdn.discordapp.com/avatar-decoration-presets/a_1.png?size=256&passthrough=false",
    );
    assert_eq!(
        preset.moving_picture().as_deref(),
        Some(
            "https://cdn.discordapp.com/avatar-decoration-presets/a_1.png?size=256&passthrough=true"
        )
    );
    // An effect's thumbnail is a still (Discord's are PNGs of one frame):
    // its layers play it.
    let mut effect = with_item(
        ShopKind::Effect,
        CollectibleKind::Effect,
        "https://x/thumb.png",
    );
    assert_eq!(effect.moving_picture(), None);
    assert_eq!(effect.effect(), None, "none without layers");
    let layer = |src: &str| crate::chat::EffectLayer {
        src: src.into(),
        x: 0,
        y: 0,
        start: 0,
        duration: 5000,
        looped: false,
        loop_delay: 0,
    };
    effect.items[0].effect = Some(crate::chat::ProfileEffect {
        sku: "1".into(),
        still: None,
        layers: vec![
            layer("https://x/a#effect-preview"),
            layer("https://x/b#effect-preview"),
        ],
    });
    assert_eq!(
        effect.moving_pictures(),
        ["https://x/a#effect-preview", "https://x/b#effect-preview"]
    );
    assert_eq!(effect.effect().unwrap().layers.len(), 2);
    let frame = with_item(
        ShopKind::Frame,
        CollectibleKind::Frame,
        &format!("{cdn}/1/9/static"),
    );
    assert_eq!(frame.moving_picture(), None, "a frame's layers are stills");
    // A bundle shows its own art, as Discord's Shop does, and plays its
    // video (a WebM, which decodes as a moving picture), rather than its
    // first item's.
    let mut bundle = with_item(
        ShopKind::Bundle,
        CollectibleKind::Decoration,
        &format!("{cdn}/1/static"),
    );
    bundle.picture = Some("https://x/b.png".into());
    bundle.animated = Some("https://x/b.webm".into());
    assert_eq!(bundle.preview_picture(), Some("https://x/b.png"));
    assert_eq!(bundle.moving_pictures(), ["https://x/b.webm"]);
    bundle.animated = None;
    assert_eq!(bundle.moving_picture(), None);
    bundle.picture = None;
    assert_eq!(
        bundle.moving_picture(),
        Some(format!("{cdn}/1/animated")),
        "without art of its own, its first item's"
    );
}

/// The pictures of the cards in view and near stay while the Shop shows,
/// past the trim of pictures off screen and a profile frame's layer with
/// them, so its cards don't blink, let go of and asked for again; every
/// card's go as it closes, those scrolled past too.
#[test]
fn the_shops_pictures_stay_while_it_shows_and_go_as_it_closes() {
    let frame = "https://cdn.discordapp.com/media/v1/collectibles-shop/31/a/static";
    let mut catalog = catalog();
    catalog.categories[0].products[0].items[0].picture = Some("ghost.png".into());
    let mut framed = product("31", ShopKind::Frame, "Gold", 199, None);
    framed.items = vec![Collectible {
        kind: CollectibleKind::Frame,
        sku: "31".into(),
        product: "31".into(),
        name: "Gold".into(),
        picture: Some(frame.into()),
        frame: Vec::new(),
        effect: None,
    }];
    catalog.categories[1].products.push(framed);
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog))));
    let shop = ["ghost.png", frame];
    input(
        &mut app,
        ShopInput::InView {
            cards: vec!["11".into()],
            near: shop.map(String::from).to_vec(),
            away: vec![],
            rests: true,
        },
    );
    for url in shop
        .map(String::from)
        .into_iter()
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    for url in shop {
        assert!(app.state.pictures.contains_key(url), "{url} stays");
        assert!(app.picture_requested(url), "{url} isn't asked for again");
    }
    assert!(!app.state.pictures.contains_key("0.png"), "the trim ran");
    // Scrolled past, and then closed.
    input(
        &mut app,
        ShopInput::InView {
            cards: vec![],
            near: vec![],
            away: vec![],
            rests: true,
        },
    );
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    for url in shop {
        assert!(!app.state.pictures.contains_key(url), "{url} goes");
        assert!(!app.picture_requested(url), "{url} is asked for again");
    }
}

/// A bundle whose own art doesn't come is asked for once more, and shows
/// the pictures of what it gives until it does, rather than the Shop's glyph
/// for good.
#[test]
fn a_late_bundles_art_is_asked_for_again_with_what_shows_instead() {
    let cdn = "https://cdn.discordapp.com/media/v1/collectibles-shop";
    let art = format!("{cdn}/bundle-fg-static/21");
    let parts = [format!("{cdn}/211/static"), format!("{cdn}/212/static")];
    let mut catalog = catalog();
    let bundle = &mut catalog.categories[1].products[0];
    bundle.picture = Some(art.clone());
    bundle.items = [CollectibleKind::Decoration, CollectibleKind::Nameplate]
        .into_iter()
        .zip(&parts)
        .map(|(kind, still)| Collectible {
            kind,
            sku: still.clone(),
            product: "21".into(),
            name: "Glitter".into(),
            picture: Some(still.clone()),
            frame: Vec::new(),
            effect: None,
        })
        .collect();
    assert_eq!(bundle.preview_picture(), Some(art.as_str()));
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(catalog))));
    let wanted = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) => Some(urls),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect()
    };
    let effects = input(
        &mut app,
        ShopInput::InView {
            cards: vec!["21".into()],
            near: vec![art.clone()],
            away: vec![],
            rests: true,
        },
    );
    let first = wanted(&effects);
    assert!(first.contains(&art));
    assert!(!parts.iter().any(|part| first.contains(part)), "{first:?}");
    assert!(!app.state.shop.is_late(&art));
    let again = wanted(&input(&mut app, ShopInput::Late(vec![art.clone()])));
    assert!(again.contains(&art), "{again:?}");
    assert!(parts.iter().all(|part| again.contains(part)), "{again:?}");
    assert!(app.state.shop.is_late(&art));
    // They go with the Shop, and the art is waited for afresh.
    for url in &parts {
        app.apply(Event::Picture {
            url: url.clone(),
            picture: Arc::new(Picture::default()),
        });
        assert!(app.state.pictures.contains_key(url));
    }
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert!(!app.state.shop.is_late(&art));
    assert!(
        !parts
            .iter()
            .any(|part| app.state.pictures.contains_key(part))
    );
}

/// A catalog whose products' previews move, `count` decorations after the
/// preview's.
fn moving_catalog(count: usize) -> ShopCatalog {
    let mut found = catalog();
    found.categories[1].products.extend(
        (0..count)
            .map(|index| product(&format!("9{index}"), ShopKind::Decoration, "More", 99, None)),
    );
    for product in found
        .categories
        .iter_mut()
        .flat_map(|category| &mut category.products)
    {
        let sku = product.sku.clone();
        if let Some(item) = product.items.first_mut() {
            item.picture = Some(format!(
                "https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/static"
            ));
        }
    }
    found
}

/// As the Shop shows, the stills of its next cards, in its order, then what
/// the first of them play, go to the disk cache ahead, behind what's shown
/// and not into memory, each once a session; so what's scrolled to plays at
/// once. Not the whole catalog's, nor while it doesn't show.
#[test]
fn the_next_cards_pictures_go_to_the_disk_cache_ahead_once() {
    use crate::application::shop::{PRECACHED_MOVING, PRECACHED_STILLS};
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    let effects = app.apply(Event::Shop(ShopAnswer::Loaded(Ok(moving_catalog(80)))));
    let urls = prefetched(&effects).expect("pictures fetched ahead");
    let moving = |urls: &[String]| urls.iter().filter(|url| url.ends_with("/animated")).count();
    assert_eq!(
        moving(urls),
        PRECACHED_MOVING - 1,
        "the first screen's, but the bundle's, which has no moving art"
    );
    assert!(urls[0].ends_with("/11/static"), "{}", urls[0]);
    let stills = urls.iter().filter(|url| url.ends_with("/static")).count();
    assert_eq!(
        stills,
        PRECACHED_STILLS - 1,
        "two screens', not every card's"
    );
    assert_eq!(moving(&urls[..stills]), 0, "the stills go first");
    assert!(urls[stills].ends_with("/11/animated"), "{}", urls[stills]);
    // Scrolled on, the moving pictures of the cards after go too.
    let scrolled = ShopInput::InView {
        cards: vec!["920".into(), "921".into()],
        near: vec![],
        away: vec![],
        rests: true,
    };
    let after = prefetched(&input(&mut app, scrolled))
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    assert!(after.iter().any(|url| url.ends_with("/939/animated")));
    assert!(after.iter().all(|url| !urls.contains(url)));
    assert!(!app.picture_requested(&urls[0]), "not into memory");
    // Asked again, nothing new: each goes once.
    assert_eq!(
        prefetched(&input(&mut app, ShopInput::Search(String::new()))),
        None
    );
    // Another order shows other cards first: theirs go, once.
    let effects = input(&mut app, ShopInput::Sort(ShopSort::PriceHigh));
    let more = prefetched(&effects)
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    assert!(more.iter().all(|url| !urls.contains(url)));
    // Closed, it sends nothing ahead.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert_eq!(
        prefetched(&input(&mut app, ShopInput::Sort(ShopSort::PriceLow))),
        None
    );
}

/// A call, and a stream watched in it, needs the line more than what nobody
/// looks at yet, which goes once it's over.
#[test]
fn nothing_goes_ahead_while_a_call_is_on() {
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.state.voice.room = Some("lounge".into());
    let effects = app.apply(Event::Shop(ShopAnswer::Loaded(Ok(moving_catalog(9)))));
    assert_eq!(prefetched(&effects), None);
    app.state.voice.room = None;
    let effects = input(&mut app, ShopInput::Search(String::new()));
    assert!(prefetched(&effects).is_some());
}

/// What a scroll leaves behind before it came is called off, and asked for
/// again as it's scrolled back to; what came stays.
#[test]
fn what_is_scrolled_past_is_called_off() {
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(moving_catalog(80)))));
    let view = |card: &str, near: [&str; 2]| ShopInput::InView {
        cards: vec![card.into()],
        near: near.map(str::to_owned).to_vec(),
        away: vec![],
        rests: true,
    };
    input(&mut app, view("920", ["came.png", "coming.png"]));
    let moving = "https://cdn.discordapp.com/media/v1/collectibles-shop/920/animated";
    app.dispatch(Action::LoadPictures(
        ["came.png", "coming.png", moving]
            .map(str::to_owned)
            .to_vec(),
    ));
    app.apply(Event::Picture {
        url: "came.png".into(),
        picture: Arc::default(),
    });
    let called_off = |effects: &[Effect]| {
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::CancelPictures(urls))) => {
                Some(urls.clone())
            }
            _ => None,
        })
    };
    let effects = input(&mut app, view("921", ["next.png", "last.png"]));
    assert_eq!(
        called_off(&effects).expect("called off"),
        ["coming.png", moving]
    );
    assert!(app.state.pictures.contains_key("came.png"));
    assert!(app.lacks_picture("coming.png"), "asked for again in view");
    let effects = input(&mut app, view("921", ["next.png", "last.png"]));
    assert_eq!(called_off(&effects), None);
}

/// The stills in view go first, then what plays there, then the stills a
/// screen away.
#[test]
fn the_shops_pictures_are_asked_for_in_the_order_theyre_needed() {
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(moving_catalog(0)))));
    input(
        &mut app,
        ShopInput::InView {
            cards: vec!["22".into()],
            near: vec!["view.png".into()],
            away: vec!["away.png".into()],
            rests: true,
        },
    );
    let moving = "https://cdn.discordapp.com/media/v1/collectibles-shop/22/animated";
    let order: Vec<&str> = app.state.shop.pictures(true).collect();
    assert_eq!(order, ["view.png", moving, "away.png"]);
}

/// The moving picture of a card in view, or of the open details, stays
/// past the trim of pictures off screen while it plays, so it doesn't stop
/// to be fetched again; it's an ordinary picture once it doesn't.
#[test]
fn a_playing_previews_moving_picture_stays_while_it_plays() {
    let mut app = connected();
    app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    app.apply(Event::Shop(ShopAnswer::Loaded(Ok(moving_catalog(0)))));
    let moving = "https://cdn.discordapp.com/media/v1/collectibles-shop/22/animated";
    assert!(!app.state.shop.pictures(true).any(|url| url == moving));
    let in_view = |cards: &[&str]| ShopInput::InView {
        cards: cards.iter().map(|sku| (*sku).to_owned()).collect(),
        near: vec![],
        away: vec![],
        rests: true,
    };
    input(&mut app, in_view(&["22"]));
    assert!(
        app.state.shop.pictures(true).any(|url| url == moving),
        "in view"
    );
    for url in std::iter::once(moving.to_owned())
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(
        app.state.pictures.contains_key(moving),
        "kept through the trim"
    );
    assert!(!app.state.pictures.contains_key("0.png"), "the trim ran");
    input(&mut app, in_view(&[]));
    assert!(!app.state.shop.pictures(true).any(|url| url == moving));
    // The details play it too.
    input(&mut app, ShopInput::Details(Some("22".into())));
    assert!(
        app.state.shop.pictures(true).any(|url| url == moving),
        "in the details"
    );
    assert!(!app.state.shop.pictures(false).any(|url| url == moving));
}

/// The preview's Shop sends nothing ahead: it has no Discord.
#[test]
fn the_previews_shop_sends_no_moving_pictures_ahead() {
    let mut app = connected();
    app.state.preview = true;
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    assert_eq!(prefetched(&effects), None);
}
