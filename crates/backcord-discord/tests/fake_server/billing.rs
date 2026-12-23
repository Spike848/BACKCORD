//! Nitro, Subscriptions and Billing: each order goes once, at the price
//! confirmed, and one without an answer is looked up, never sent again.

use backcord_discord::billing::{Kind, Order, Purpose, Quote, Status, Went};

use super::*;

const NITRO_MONTHLY: &str = "511651880837840896";
const NITRO_YEARLY: &str = "511651885459963904";

fn mode(server: &str, mode: &str) {
    control(
        server,
        "POST",
        &format!("/_control/billing?mode={mode}"),
        "",
    );
}

fn orders(server: &str) -> Vec<serde_json::Value> {
    serde_json::from_str(&control(server, "GET", "/_control/billing-orders", "")).unwrap()
}

fn order(purpose: &Purpose, source: &str, quote: Quote, load_id: &str) -> Order {
    Order {
        purpose: purpose.clone(),
        source: source.to_owned(),
        quote,
        load_id: load_id.to_owned(),
    }
}

/// Subscribed once, changed to a year, canceled to its period's end and
/// kept again; the methods and payments read and changed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn subscribes_changes_cancels_and_resumes() {
    let fixture = Fixture::start("subscribes_changes_cancels_and_resumes").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let found = discord.billing().await.unwrap();
    assert_eq!(found.subscriptions.len(), 1);
    assert_eq!(found.subscriptions[0].kind, Kind::Server);
    assert_eq!(found.subscriptions[0].renewal.as_ref().unwrap().total, 499);
    assert_eq!(found.plans.len(), 4);
    assert_eq!(found.methods[0].expires, Some((12, 2030)));
    let card = found.methods[0].source.id.clone();

    let nitro = Purpose::Subscribe {
        plan: NITRO_MONTHLY.into(),
    };
    let quote = discord.quote(&nitro, &card).await.unwrap();
    assert_eq!(quote.now.as_ref().unwrap().total, 999);
    let first = order(&nitro, &card, quote, "load-1");
    assert_eq!(discord.pay(&first).await, Went::Done);
    // Confirmed again, it finds Nitro there and sends nothing.
    assert!(matches!(discord.pay(&first).await, Went::Refused(_)));
    assert_eq!(orders(server).len(), 1);

    let own = |found: backcord_discord::billing::Overview| {
        found
            .subscriptions
            .into_iter()
            .find(|found| found.kind == Kind::Nitro)
            .unwrap()
    };
    let id = own(discord.billing().await.unwrap()).id;
    let year = Purpose::Change {
        subscription: id.clone(),
        plan: NITRO_YEARLY.into(),
    };
    let quote = discord.quote(&year, &card).await.unwrap();
    assert_eq!(quote.renewal.total, 9999);
    assert_eq!(
        discord.pay(&order(&year, &card, quote, "load-2")).await,
        Went::Done
    );
    let changed = own(discord.billing().await.unwrap());
    assert_eq!(changed.items[0].plan, NITRO_YEARLY);

    assert_eq!(discord.cancel_subscription(&id).await, Went::Done);
    let canceled = own(discord.billing().await.unwrap());
    assert_eq!(canceled.status, Status::Canceled);
    assert!(canceled.ends.is_some(), "it works until then");
    let resume = Purpose::Resume {
        subscription: id.clone(),
    };
    let quote = discord.quote(&resume, &card).await.unwrap();
    assert!(quote.now.is_none(), "nothing is charged now");
    assert_eq!(
        discord.pay(&order(&resume, &card, quote, "load-3")).await,
        Went::Done
    );
    assert_eq!(own(discord.billing().await.unwrap()).status, Status::Active);
    let charged = orders(server)
        .iter()
        .filter(|order| order["charged"] == true)
        .count();
    assert_eq!(charged, 2, "the plan and its change");

    let payments = discord.billing_payments(2, None).await.unwrap();
    assert_eq!(payments.len(), 2);
    let older = discord
        .billing_payments(2, Some(&payments[1].id))
        .await
        .unwrap();
    assert_eq!(older[0].item, "Server Boost");
    let address = discord.billing_address(&card).await.unwrap();
    assert_eq!(address.0[0], "Alice Example");
    let other = found.methods[1].source.id.clone();
    discord.default_method(&other).await.unwrap();
    discord.remove_method(&card).await.unwrap();
    let methods = discord.billing().await.unwrap().methods;
    assert_eq!(methods.len(), 1);
    assert!(methods[0].source.default && methods[0].source.id == other);
}

/// What can go wrong with an order: another price, a card declined, the
/// bank's page, no method; and no answer, after which nothing is sent again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn an_order_is_never_charged_twice_nor_at_another_price() {
    let fixture = Fixture::start("an_order_is_never_charged_twice_nor_at_another_price").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let card = discord.billing().await.unwrap().methods[0]
        .source
        .id
        .clone();
    let nitro = Purpose::Subscribe {
        plan: NITRO_MONTHLY.into(),
    };
    let quote = discord.quote(&nitro, &card).await.unwrap();
    let nitro_order = |load_id: &str| order(&nitro, &card, quote.clone(), load_id);

    mode(server, "dearer");
    let went = discord.pay(&nitro_order("load-1")).await;
    assert!(
        matches!(&went, Went::Repriced(quote) if quote.renewal.total == 1099),
        "{went:?}"
    );
    mode(server, "no-method");
    assert!(discord.quote(&nitro, &card).await.is_err());
    assert!(matches!(
        discord.pay(&nitro_order("load-1")).await,
        Went::Unsent(_)
    ));
    assert!(orders(server).is_empty(), "neither was sent");

    mode(server, "declined");
    assert_eq!(
        discord.pay(&nitro_order("load-1")).await,
        Went::Refused("Discord refused: Your card was declined".into())
    );
    mode(server, "bank");
    assert_eq!(
        discord.pay(&nitro_order("load-2")).await,
        Went::Elsewhere {
            url: Some("https://bank.example/3ds".into())
        }
    );
    mode(server, "down");
    assert!(matches!(
        discord.pay(&nitro_order("load-3")).await,
        Went::NotSeen(_)
    ));
    assert_eq!(orders(server).len(), 3, "each once");

    // Charged, and the answer lost: found on the account, not sent again.
    mode(server, "lost");
    assert_eq!(discord.pay(&nitro_order("load-3")).await, Went::Done);
    let sent = orders(server);
    assert_eq!(sent.len(), 4);
    assert_eq!(
        sent.iter().filter(|order| order["charged"] == true).count(),
        1
    );
}
