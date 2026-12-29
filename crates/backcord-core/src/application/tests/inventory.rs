//! Server Boost and Gift Inventory: each list read as its page shows, a
//! boost moved or canceled only after asking and the list read again or
//! changed in place, and gift links made and revoked.

use super::*;
use crate::application::{BoostNotice, BoostQuestion, InventoryInput};
use crate::chat::{BoostSlot, BoostTerm, Gift, GiftLink, InventoryAnswer, InventoryAsk};

fn input(app: &mut Application, input: InventoryInput) -> Vec<Effect> {
    app.dispatch(Action::Inventory(input))
}

fn asked(effects: &[Effect]) -> Option<&InventoryAsk> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Inventory(ask)))] => Some(ask),
        _ => None,
    }
}

fn slot(id: &str, server: Option<&str>) -> BoostSlot {
    BoostSlot {
        id: id.into(),
        server: server.map(str::to_owned),
        since: None,
        canceled: false,
        term: BoostTerm::Unknown,
        cooldown: None,
    }
}

#[test]
fn boosts_changed_elsewhere_are_read_again_once_somebody_read_them() {
    let mut app = discord_server();
    let changed = |app: &mut Application| app.apply(Event::BoostsChanged(None));
    assert!(changed(&mut app).is_empty(), "nobody read them");
    let read = |app: &mut Application| {
        app.apply(Event::Inventory(InventoryAnswer::Boosts(Ok(vec![slot(
            "1", None,
        )]))))
    };
    input(&mut app, InventoryInput::LoadBoosts);
    assert!(changed(&mut app).is_empty() && changed(&mut app).is_empty());
    let effects = read(&mut app);
    assert_eq!(asked(&effects), Some(&InventoryAsk::Boosts), "once more");
    assert!(app.state.inventory.boosts_read > 0);
    assert!(read(&mut app).is_empty());
    let effects = changed(&mut app);
    assert_eq!(asked(&effects), Some(&InventoryAsk::Boosts));
}

#[test]
fn moves_a_boost_after_asking_and_reads_the_boosts_again() {
    let mut app = discord_server();
    let effects = input(&mut app, InventoryInput::LoadBoosts);
    assert_eq!(asked(&effects), Some(&InventoryAsk::Boosts));
    assert!(
        input(&mut app, InventoryInput::LoadBoosts).is_empty(),
        "one read at a time"
    );
    app.apply(Event::Inventory(InventoryAnswer::Boosts(Ok(vec![slot(
        "1", None,
    )]))));
    let server = app.state.servers[0].id.clone();
    // Choosing the server asks nothing of Discord yet.
    input(
        &mut app,
        InventoryInput::Ask(Some(BoostQuestion::Pick { slot: "1".into() })),
    );
    assert!(input(&mut app, InventoryInput::Confirm).is_empty());
    input(
        &mut app,
        InventoryInput::Ask(Some(BoostQuestion::Move {
            slot: "1".into(),
            server: server.clone(),
        })),
    );
    let effects = input(&mut app, InventoryInput::Confirm);
    assert_eq!(
        asked(&effects),
        Some(&InventoryAsk::Boost {
            slot: "1".into(),
            server: server.clone()
        })
    );
    assert!(app.state.inventory.busy);
    input(&mut app, InventoryInput::Ask(None));
    assert!(
        app.state.inventory.asking.is_some(),
        "kept while Discord answers"
    );
    app.apply(Event::Inventory(InventoryAnswer::Boosted {
        slot: "1".into(),
        server: server.clone(),
        result: Err("on cooldown".into()),
    }));
    assert_eq!(app.state.inventory.error.as_deref(), Some("on cooldown"));
    input(&mut app, InventoryInput::Confirm);
    let effects = app.apply(Event::Inventory(InventoryAnswer::Boosted {
        slot: "1".into(),
        server,
        result: Ok(()),
    }));
    assert!(app.state.inventory.asking.is_none());
    let name = app.state.servers[0].name.clone();
    assert_eq!(app.state.inventory.notice, Some(BoostNotice::Boosted(name)));
    assert_eq!(asked(&effects), Some(&InventoryAsk::Boosts), "read again");
}

#[test]
fn cancels_a_boost_and_shows_it_changed() {
    let mut app = discord_server();
    input(&mut app, InventoryInput::LoadBoosts);
    app.apply(Event::Inventory(InventoryAnswer::Boosts(Ok(vec![slot(
        "1",
        Some("discord:1"),
    )]))));
    input(
        &mut app,
        InventoryInput::Ask(Some(BoostQuestion::Cancel { slot: "1".into() })),
    );
    let effects = input(&mut app, InventoryInput::Confirm);
    assert_eq!(
        asked(&effects),
        Some(&InventoryAsk::Cancel {
            slot: "1".into(),
            cancel: true
        })
    );
    let mut canceled = slot("1", Some("discord:1"));
    canceled.canceled = true;
    app.apply(Event::Inventory(InventoryAnswer::Canceled {
        slot: "1".into(),
        cancel: true,
        result: Ok(canceled),
    }));
    let boosts = app.state.inventory.boosts.value.clone().unwrap();
    assert!(boosts[0].canceled);
    assert_eq!(app.state.inventory.notice, Some(BoostNotice::Canceled));
}

#[test]
fn a_typed_gift_code_opens_as_a_link_naming_no_room() {
    let mut app = discord_server();
    app.state.discord_online = true;
    app.state.selected = app.state.rooms.first().map(|room| room.id.clone());
    let effects = app.dispatch(Action::OpenGiftCode("abc".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveGift { code }))] if code == "abc"
    ));
    assert_eq!(
        app.state.gift.as_ref().and_then(|gift| gift.room.clone()),
        None
    );
}

#[test]
fn makes_and_revokes_gift_links() {
    let mut app = discord_server();
    let effects = input(&mut app, InventoryInput::LoadGifts);
    assert_eq!(asked(&effects), Some(&InventoryAsk::Gifts));
    app.apply(Event::Inventory(InventoryAnswer::Gifts(Ok(vec![Gift {
        sku: "5".into(),
        plan: Some("6".into()),
        name: "Nitro".into(),
        interval: Some((1, 1)),
        copies: 2,
        codes: vec![],
    }]))));
    let make = || InventoryInput::MakeLink {
        sku: "5".into(),
        plan: Some("6".into()),
    };
    assert!(asked(&input(&mut app, make())).is_some());
    assert!(input(&mut app, make()).is_empty(), "one at a time");
    app.apply(Event::Inventory(InventoryAnswer::LinkMade {
        sku: "5".into(),
        plan: Some("6".into()),
        result: Ok(GiftLink {
            code: "abc".into(),
            expires: None,
        }),
    }));
    let codes = |app: &Application| {
        app.state.inventory.gifts.value.clone().unwrap()[0]
            .codes
            .len()
    };
    assert_eq!(codes(&app), 1);
    assert!(app.state.inventory.making.is_empty());
    let effects = input(&mut app, InventoryInput::Revoke("abc".into()));
    assert_eq!(asked(&effects), Some(&InventoryAsk::Revoke("abc".into())));
    app.apply(Event::Inventory(InventoryAnswer::Revoked {
        code: "abc".into(),
        result: Ok(()),
    }));
    assert_eq!(codes(&app), 0);
    app.apply(Event::Inventory(InventoryAnswer::Revoked {
        code: "abc".into(),
        result: Err("Unknown Gift Code".into()),
    }));
    assert_eq!(
        app.state.inventory.gift_error.as_deref(),
        Some("Unknown Gift Code")
    );
}
