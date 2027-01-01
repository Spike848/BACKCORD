//! Nitro, Subscriptions and Billing, as Discord documents them
//! (https://docs.discord.food/resources/subscription, .../billing,
//! .../payment and .../store): the account's subscriptions with what they
//! renew at, the plans Nitro is sold by, the saved payment methods and the
//! payments made; and an [`Order`] paid with a saved method, once, at the
//! totals Discord's preview gave ([`crate::service::Discord::pay`]).
//!
//! Nothing here is kept on disk or logged. A card is its brand, last four
//! digits and expiry; an email a wallet goes by isn't even read. See
//! docs/discord/billing.md.

use serde_json::{Value, json};

use crate::shop::{PaymentSource, Tier};

/// The SKUs Nitro is sold as, the cheaper first.
pub const NITRO_BASIC: &str = "978380684370378762";
pub const NITRO: &str = "521847234246082599";
pub const SOLD: [&str; 2] = [NITRO_BASIC, NITRO];

/// Discord's `status` of a subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unpaid,
    Active,
    PastDue,
    Canceled,
    Ended,
    OnHold,
    Retrying,
    Paused,
    PausePending,
    Unknown,
}

impl Status {
    fn of(status: Option<u64>) -> Self {
        match status {
            Some(0) => Self::Unpaid,
            Some(1) => Self::Active,
            Some(2) => Self::PastDue,
            Some(3) => Self::Canceled,
            Some(4) => Self::Ended,
            Some(6) => Self::OnHold,
            Some(7) => Self::Retrying,
            Some(8) => Self::Paused,
            Some(9) => Self::PausePending,
            _ => Self::Unknown,
        }
    }
}

/// The values of `status` a subscription is set to.
const ACTIVE: u8 = 1;
const CANCELED: u8 = 3;

/// Discord's `type` of a subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nitro,
    Server,
    App,
}

/// A plan a subscription has, and how many of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub plan: String,
    pub quantity: u64,
}

/// One of the account's subscriptions. Times are Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    pub kind: Kind,
    pub status: Status,
    pub items: Vec<Item>,
    /// What the items become at the renewal, when a change waits for it.
    pub next_items: Vec<Item>,
    /// The plan's name, when its entitlements say it.
    pub name: Option<String>,
    pub currency: String,
    /// The end of the period paid for.
    pub ends: Option<u64>,
    pub trial_ends: Option<u64>,
    pub source: Option<String>,
    /// Another store bills it, such as a phone's: only that store changes it.
    pub elsewhere: bool,
    /// What it renews at, from Discord's preview; none when it doesn't
    /// renew or Discord didn't say.
    pub renewal: Option<Invoice>,
}

impl Subscription {
    /// Whether it still gives what it's for, or will once paid.
    pub fn live(&self) -> bool {
        !matches!(self.status, Status::Ended | Status::Unknown)
    }

    /// Whether it can be kept again: canceled, its period not over.
    pub fn resumable(&self, now_ms: u64) -> bool {
        self.status == Status::Canceled
            && !self.elsewhere
            && self.ends.is_some_and(|ends| ends > now_ms)
    }

    /// Whether it can be canceled here.
    pub fn cancelable(&self) -> bool {
        !self.elsewhere
            && matches!(
                self.status,
                Status::Active | Status::PastDue | Status::Retrying | Status::OnHold
            )
    }

    fn has(&self, plan: &str) -> bool {
        self.items
            .iter()
            .chain(&self.next_items)
            .any(|item| item.plan == plan)
    }
}

/// The items of a list of them; empty for none.
fn items(list: &Value) -> Vec<Item> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(Item {
                id: item["id"].as_str().unwrap_or_default().to_owned(),
                plan: item["plan_id"].as_str()?.to_owned(),
                quantity: item["quantity"].as_u64().unwrap_or(1),
            })
        })
        .collect()
}

fn time(value: &Value) -> Option<u64> {
    value.as_str().and_then(crate::message::iso_ms)
}

/// One subscription as Discord gives it.
pub fn subscription(found: &Value) -> Option<Subscription> {
    let plan_name = |entitlement: &Value| {
        entitlement["subscription_plan"]["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned)
    };
    Some(Subscription {
        id: found["id"].as_str()?.to_owned(),
        kind: match found["type"].as_u64() {
            Some(2) => Kind::Server,
            Some(3) => Kind::App,
            _ => Kind::Nitro,
        },
        status: Status::of(found["status"].as_u64()),
        items: items(&found["items"]),
        next_items: items(&found["renewal_mutations"]["items"]),
        name: found["entitlements"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(plan_name),
        currency: found["currency"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase(),
        ends: time(&found["current_period_end"]),
        trial_ends: time(&found["trial_ends_at"]),
        source: found["payment_source_id"].as_str().map(str::to_owned),
        // Stripe, Braintree and Adyen are Discord's own; the rest are
        // stores of others.
        elsewhere: found["payment_gateway"]
            .as_u64()
            .is_some_and(|gateway| !matches!(gateway, 1 | 2 | 5)),
        renewal: None,
    })
}

/// The subscriptions in `GET /users/@me/billing/subscriptions`, but those
/// over.
pub fn subscriptions(answer: &Value) -> Vec<Subscription> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(subscription)
        .filter(Subscription::live)
        .collect()
}

/// A plan Nitro is sold by: a month or a year of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub sku: String,
    /// Each year, rather than each month.
    pub yearly: bool,
    /// Its price before what the preview adds, by method.
    pub price: Tier,
}

/// The plans on sale in
/// `GET /store/published-listings/skus/{sku}/subscription-plans`: monthly
/// and yearly ones with a price, no gifts, trials or odd lengths.
pub fn plans(answer: &Value) -> Vec<Plan> {
    let mut found: Vec<Plan> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter(|plan| plan["interval_count"].as_u64() == Some(1))
        .filter_map(|plan| {
            let yearly = match plan["interval"].as_u64()? {
                1 => false,
                2 => true,
                _ => return None,
            };
            // Purchase type 0 is the account's own subscribing.
            let price = Tier::parse(&plan["prices"]["0"]);
            price.money.as_ref().filter(|price| price.amount > 0)?;
            Some(Plan {
                id: plan["id"].as_str()?.to_owned(),
                sku: plan["sku_id"].as_str()?.to_owned(),
                yearly,
                price,
            })
        })
        .collect();
    found.sort_by_key(|plan| plan.yearly);
    found
}

/// A saved payment method as Billing lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    /// Its email is left out.
    pub source: PaymentSource,
    /// The month and year a card ends.
    pub expires: Option<(u32, u32)>,
}

/// The methods in `GET /users/@me/billing/payment-sources`, the default
/// first.
pub fn methods(answer: &Value) -> Vec<Method> {
    let expires = |id: &str| {
        let found = answer
            .as_array()?
            .iter()
            .find(|source| source["id"].as_str() == Some(id))?;
        let number = |field: &str| u32::try_from(found[field].as_u64()?).ok();
        Some((number("expires_month")?, number("expires_year")?))
    };
    crate::shop::payment_sources(answer)
        .into_iter()
        .map(|source| Method {
            expires: expires(&source.id),
            source: PaymentSource {
                email: None,
                ..source
            },
        })
        .collect()
}

/// What Nitro, Subscriptions and Billing show of the account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    pub subscriptions: Vec<Subscription>,
    pub methods: Vec<Method>,
    /// Nitro's plans on sale, the cheaper first; none when Discord didn't
    /// give them.
    pub plans: Vec<Plan>,
}

/// Whose a payment method is, asked with a click and dropped as its page
/// is left. Its `Debug` says nothing of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Address(pub Vec<String>);

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Address(..)")
    }
}

/// The billing address of `GET /users/@me/billing/payment-sources/{id}`,
/// line by line, whichever Discord gives.
pub fn address(answer: &Value) -> Address {
    let address = &answer["billing_address"];
    let field = |name: &str| address[name].as_str().map(str::trim).unwrap_or_default();
    let together = |parts: &[&str]| {
        parts
            .iter()
            .copied()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    Address(
        [
            together(&[field("name")]),
            together(&[field("line_1")]),
            together(&[field("line_2")]),
            together(&[field("postal_code"), field("city"), field("state")]),
            together(&[field("country")]),
        ]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect(),
    )
}

/// How a payment stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentState {
    Pending,
    Completed,
    Failed,
    Reversed,
    Refunded,
    Canceled,
    Unknown,
}

/// A payment made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payment {
    pub id: String,
    pub at: Option<u64>,
    pub item: String,
    pub amount: i64,
    pub refunded: i64,
    pub currency: String,
    pub exponent: u8,
    pub state: PaymentState,
    pub gift: bool,
    /// What paid it, its email left out.
    pub source: Option<PaymentSource>,
}

/// The payments in `GET /users/@me/billing/payments`, the latest first.
pub fn payments(answer: &Value) -> Vec<Payment> {
    const GIFT: u64 = 1;
    let mut found: Vec<Payment> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|payment| {
            let currency = payment["currency"].as_str()?.to_ascii_lowercase();
            let source = Value::Array(vec![payment["payment_source"].clone()]);
            Some(Payment {
                id: payment["id"].as_str()?.to_owned(),
                at: time(&payment["created_at"]),
                item: payment["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                amount: payment["amount"].as_i64()?,
                refunded: payment["amount_refunded"].as_i64().unwrap_or(0),
                exponent: exponent(&currency),
                currency,
                state: match payment["status"].as_u64() {
                    Some(0) => PaymentState::Pending,
                    Some(1) => PaymentState::Completed,
                    Some(2) => PaymentState::Failed,
                    Some(3) => PaymentState::Reversed,
                    Some(4) => PaymentState::Refunded,
                    Some(5) => PaymentState::Canceled,
                    _ => PaymentState::Unknown,
                },
                gift: payment["flags"].as_u64().unwrap_or(0) & GIFT != 0,
                source: methods(&source).pop().map(|method| method.source),
            })
        })
        .collect();
    found.sort_by_key(|payment| std::cmp::Reverse(snowflake(&payment.id)));
    found
}

/// An id's place in time.
fn snowflake(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

/// How many digits a currency's smallest unit is, where an answer doesn't
/// say: ISO 4217's, Discord's own Orbs whole.
fn exponent(currency: &str) -> u8 {
    match currency {
        crate::shop::ORBS
        | "jpy"
        | "krw"
        | "vnd"
        | "clp"
        | "pyg"
        | "xaf"
        | "xof"
        | "xpf"
        | "bif"
        | "djf"
        | "gnf"
        | "kmf"
        | "rwf"
        | "vuv" => 0,
        "kwd" | "bhd" | "omr" | "jod" | "tnd" => 3,
        _ => 2,
    }
}

/// What Discord would charge, from one of its previews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invoice {
    pub subtotal: i64,
    pub tax: i64,
    pub total: i64,
    pub currency: String,
    pub exponent: u8,
    pub tax_inclusive: bool,
    /// The period it pays for.
    pub from: Option<u64>,
    pub until: Option<u64>,
}

/// The invoice in a preview's answer; none without a total and a currency.
pub fn invoice(answer: &Value) -> Option<Invoice> {
    let found = crate::shop::invoice(answer)?;
    let said = answer["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|item| item["unit_price"]["exponent"].as_u64())
        .and_then(|exponent| u8::try_from(exponent).ok());
    Some(Invoice {
        exponent: said.unwrap_or_else(|| exponent(&found.currency)),
        subtotal: found.subtotal,
        tax: found.tax,
        total: found.total,
        currency: found.currency,
        tax_inclusive: found.tax_inclusive,
        from: time(&answer["subscription_period_start"]),
        until: time(&answer["subscription_period_end"]),
    })
}

/// What an order does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Subscribes to a plan.
    Subscribe { plan: String },
    /// Puts a plan in place of the Nitro one the subscription has.
    Change { subscription: String, plan: String },
    /// Keeps a canceled subscription, which renews again.
    Resume { subscription: String },
}

/// What an order costs: now, when anything is charged now, and at each
/// renewal from `renews` on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub now: Option<Invoice>,
    pub renewal: Invoice,
    pub renews: u64,
}

impl Quote {
    /// Whether `other` asks the same money.
    pub fn same(&self, other: &Self) -> bool {
        let money = |invoice: &Invoice| (invoice.total, invoice.currency.clone());
        self.now.as_ref().map(money) == other.now.as_ref().map(money)
            && money(&self.renewal) == money(&other.renewal)
    }
}

/// An order as confirmed: the quote the person saw goes with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub purpose: Purpose,
    pub source: String,
    pub quote: Quote,
    /// The checkout's id, which Discord tells an order sent twice by.
    pub load_id: String,
}

/// How an order, or a cancellation, went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Went {
    Done,
    /// The price isn't the one confirmed any more: nothing was sent.
    Repriced(Quote),
    /// The bank or Discord wants another step, on its own page.
    Elsewhere {
        url: Option<String>,
    },
    /// Refused, with why: nothing was charged.
    Refused(String),
    /// Not sent at all, with why: an order before it may still go through.
    Unsent(String),
    /// No answer came, and the account read again shows no change nor
    /// payment.
    NotSeen(String),
    /// No answer came, nor could the account be read again.
    Unsure(String),
}

/// The items a subscription has with `plan` in place of its Nitro plan,
/// which is one of `nitro`: the others, as Boosts, stay as they are. None
/// when it has no such plan.
pub fn changed_items(items: &[Item], plan: &str, nitro: &[String]) -> Option<Value> {
    let old = items.iter().position(|item| nitro.contains(&item.plan))?;
    Some(
        items
            .iter()
            .enumerate()
            .map(|(at, item)| {
                if at == old {
                    json!({"plan_id": plan, "quantity": 1})
                } else {
                    json!({"id": item.id, "plan_id": item.plan, "quantity": item.quantity})
                }
            })
            .collect(),
    )
}

/// The items of a subscription to `plan` alone.
pub fn new_items(plan: &str) -> Value {
    json!([{"plan_id": plan, "quantity": 1}])
}

/// The items a subscription has, as they are.
pub fn kept_items(items: &[Item]) -> Value {
    items
        .iter()
        .map(|item| json!({"id": item.id, "plan_id": item.plan, "quantity": item.quantity}))
        .collect()
}

/// The body of a preview; `renewal` asks what a renewal costs.
pub fn preview_body(items: &Value, source: &str, currency: Option<&str>, renewal: bool) -> Value {
    let mut body = json!({
        "items": items,
        "payment_source_id": source,
        "apply_entitlements": true,
        "renewal": renewal,
    });
    if let Some(currency) = currency {
        body["currency"] = json!(currency);
    }
    body
}

/// The body that sends an order: the totals the person saw, so Discord
/// refuses rather than charge another. `items` are none for one kept again.
pub fn order_body(order: &Order, items: Option<&Value>, purchase_token: &str) -> Value {
    let price = |invoice: &Invoice| json!({"amount": invoice.total, "currency": invoice.currency});
    let mut body = json!({
        "payment_source_id": order.source,
        "currency": order.quote.renewal.currency,
        "expected_renewal_price": price(&order.quote.renewal),
        "purchase_token": purchase_token,
        "load_id": order.load_id,
    });
    if let Some(now) = &order.quote.now {
        body["expected_invoice_price"] = price(now);
    }
    match items {
        Some(items) => body["items"] = items.clone(),
        None => body["status"] = json!(ACTIVE),
    }
    body
}

/// The body that cancels a subscription, which goes on to the end of the
/// period paid for.
pub fn cancel_body() -> Value {
    json!({"status": CANCELED})
}

/// What Discord knew of the account just before an order went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Before {
    /// Its live subscriptions' ids.
    pub subscriptions: Vec<String>,
    /// Its latest payment's id.
    pub payment: Option<String>,
}

/// Whether an order that had no answer went through, by the account read
/// again after it: none when nothing of it shows.
pub fn settled(
    purpose: &Purpose,
    before: &Before,
    subscriptions: &[Subscription],
    payments: &[Payment],
) -> Option<Went> {
    let find = |id: &String| subscriptions.iter().find(|found| found.id == *id);
    let changed = match purpose {
        Purpose::Subscribe { plan } => subscriptions.iter().any(|found| {
            found.has(plan)
                && found.status != Status::Unpaid
                && !before.subscriptions.contains(&found.id)
        }),
        Purpose::Change { subscription, plan } => {
            find(subscription).is_some_and(|found| found.has(plan))
        }
        Purpose::Resume { subscription } => {
            find(subscription).is_some_and(|found| found.status == Status::Active)
        }
    };
    if changed {
        return Some(Went::Done);
    }
    let last = before.payment.as_deref().map_or(0, snowflake);
    let paid = payments
        .iter()
        .find(|payment| snowflake(&payment.id) > last)?;
    match paid.state {
        PaymentState::Pending | PaymentState::Completed => Some(Went::Done),
        PaymentState::Failed | PaymentState::Canceled => {
            Some(Went::Refused("The payment was declined.".to_owned()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire() -> Value {
        json!({
            "id": "10", "type": 1, "status": 1, "currency": "EUR", "payment_gateway": 1,
            "payment_source_id": "7",
            "items": [{"id": "11", "plan_id": "100", "quantity": 1},
                      {"id": "12", "plan_id": "900", "quantity": 2}],
            "current_period_end": "2027-01-03T00:00:00+00:00",
        })
    }

    fn total(total: i64) -> Invoice {
        invoice(&json!({"total": total, "currency": "eur"})).unwrap()
    }

    #[test]
    fn reads_a_subscription_and_what_can_be_done_with_it() {
        let found = subscription(&wire()).unwrap();
        assert_eq!((found.kind, found.status), (Kind::Nitro, Status::Active));
        assert_eq!(found.currency, "eur");
        assert!(found.cancelable() && !found.resumable(0));
        let mut wire = wire();
        wire["status"] = json!(3);
        let canceled = subscription(&wire).unwrap();
        assert!(canceled.resumable(0) && !canceled.cancelable());
        assert!(!canceled.resumable(u64::MAX), "its period is over");
        // A phone's store bills it: only the store changes it.
        wire["payment_gateway"] = json!(3);
        let store = subscription(&wire).unwrap();
        assert!(store.elsewhere && !store.resumable(0) && !store.cancelable());
        wire["status"] = json!(4);
        assert!(subscriptions(&json!([wire])).is_empty(), "ended");
    }

    #[test]
    fn plans_are_those_sold_by_the_month_and_year() {
        let plan = |id: &str, interval: u64, count: u64, amount: u64| {
            json!({"id": id, "sku_id": NITRO, "interval": interval, "interval_count": count,
                "prices": {"0": {"country_prices": {"prices": [
                    {"amount": amount, "currency": "eur", "exponent": 2}]}}}})
        };
        let found = plans(&json!([
            plan("y", 2, 1, 9999),
            plan("m", 1, 1, 999),
            plan("six", 1, 6, 999),
            plan("free", 1, 1, 0)
        ]));
        let ids: Vec<&str> = found.iter().map(|plan| plan.id.as_str()).collect();
        assert_eq!(ids, ["m", "y"]);
    }

    #[test]
    fn a_method_and_a_payment_hold_no_email() {
        let source = json!({"id": "7", "type": 2, "email": "alice@example.com",
            "expires_month": 12, "expires_year": 2030});
        let found = methods(&json!([source]));
        assert_eq!(found[0].expires, Some((12, 2030)));
        let payments = payments(&json!([
            {"id": "1", "amount": 5, "currency": "jpy", "status": 4, "amount_refunded": 5,
             "flags": 1, "payment_source": source},
            {"id": "2", "amount": 999, "currency": "eur", "status": 1},
        ]));
        assert_eq!(payments[0].id, "2", "the latest first");
        assert!(payments[1].gift && payments[1].exponent == 0);
        assert!(!format!("{found:?}{payments:?}").contains("alice"));
        let kept = address(&json!({"billing_address": {"name": "Alice", "city": "Roma"}}));
        assert_eq!(kept.0, ["Alice", "Roma"]);
        assert!(!format!("{kept:?}").contains("Alice"));
    }

    #[test]
    fn a_changed_plan_leaves_the_boosts_alone() {
        let found = subscription(&wire()).unwrap();
        let changed = changed_items(&found.items, "200", &["100".into(), "200".into()]).unwrap();
        assert_eq!(
            changed,
            json!([{"plan_id": "200", "quantity": 1},
                   {"id": "12", "plan_id": "900", "quantity": 2}])
        );
        assert!(changed_items(&found.items, "200", &["300".into()]).is_none());
    }

    #[test]
    fn an_order_sends_the_totals_seen() {
        let order = Order {
            purpose: Purpose::Subscribe { plan: "100".into() },
            source: "7".into(),
            quote: Quote {
                now: Some(total(1219)),
                renewal: total(1219),
                renews: 1,
            },
            load_id: "load".into(),
        };
        let body = order_body(&order, Some(&new_items("100")), "token");
        assert_eq!(
            body["expected_invoice_price"],
            json!({"amount": 1219, "currency": "eur"})
        );
        assert_eq!(body["load_id"], "load");
        assert!(body["status"].is_null());
        let mut dearer = order.quote.clone();
        dearer.renewal = total(1300);
        assert!(!order.quote.same(&dearer));
        let mut later = order.quote.clone();
        later.renews = 2;
        assert!(order.quote.same(&later));
    }

    #[test]
    fn an_order_without_an_answer_is_known_by_what_changed() {
        let order = Purpose::Subscribe { plan: "100".into() };
        let before = Before {
            subscriptions: vec![],
            payment: Some("5".into()),
        };
        let payment = |id: &str, status: u64| {
            payments(&json!([{"id": id, "amount": 1, "currency": "eur", "status": status}]))
        };
        let found = subscriptions(&json!([wire()]));
        assert_eq!(settled(&order, &before, &found, &[]), Some(Went::Done));
        assert_eq!(
            settled(&order, &before, &[], &payment("5", 1)),
            None,
            "an old one"
        );
        assert_eq!(
            settled(&order, &before, &[], &payment("6", 1)),
            Some(Went::Done)
        );
        assert!(matches!(
            settled(&order, &before, &[], &payment("6", 2)),
            Some(Went::Refused(_))
        ));
        // One Discord lists unpaid wasn't bought: its payment decides.
        let mut unpaid = wire();
        unpaid["status"] = json!(0);
        let unpaid = subscriptions(&json!([unpaid]));
        assert_eq!(settled(&order, &before, &unpaid, &[]), None);
        assert!(matches!(
            settled(&order, &before, &unpaid, &payment("6", 2)),
            Some(Went::Refused(_))
        ));
        let resume = Purpose::Resume {
            subscription: "10".into(),
        };
        assert_eq!(settled(&resume, &before, &found, &[]), Some(Went::Done));
    }
}
