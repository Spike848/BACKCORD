//! Server Boosts and the gifts this account bought, as Discord's Server
//! Boost and Gift Inventory settings show them. Each boost is a slot of the
//! account's subscription (`GET /users/@me/guilds/premium/subscription-slots`),
//! put on a server or unused, moved to another with `PUT
//! /guilds/{id}/premium/subscriptions` (`user_premium_guild_subscription_slot_ids`)
//! once its cooldown has ended, and canceled at the end of the billing
//! period or kept again (`POST .../subscription-slots/{id}/cancel`,
//! `/uncancel`). The gifts are the entitlements it may give away (`GET
//! /users/@me/entitlements/gifts`), each kind with the links made for it
//! (`GET /users/@me/entitlements/gift-codes`), a new one made with `POST`
//! and revoked with `DELETE .../gift-codes/{code}`. See
//! https://docs.discord.food/resources/subscription and
//! https://docs.discord.food/resources/entitlement.
//!
//! A slot seldom says itself until when its boost lasts: the subscription
//! that pays for it does (`subscription_id`, [`date`]).

use serde_json::Value;

use crate::billing::{Status, Subscription};
use crate::message::{iso_ms, snowflake_ms};

/// Until when a boost lasts, in Unix milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Term {
    /// Discord doesn't say.
    #[default]
    Unknown,
    /// Paid again then, and it goes on.
    Renews(u64),
    /// It ends then: canceled, or its subscription is.
    Ends(u64),
    /// Paid for until then, by a subscription with no payment method to
    /// renew it.
    Paid(u64),
}

/// A Server Boost, as `GET /users/@me/guilds/premium/subscription-slots`
/// lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostSlot {
    /// The slot's id, which moving and canceling it take.
    pub id: String,
    /// The server it boosts; none for one not used yet.
    pub guild: Option<String>,
    /// When it was put on that server, in Unix milliseconds.
    pub since: Option<u64>,
    /// Canceled: it goes at the end of the billing period.
    pub canceled: bool,
    /// Until when it lasts; see [`date`].
    pub term: Term,
    /// Until when it can't be moved, in Unix milliseconds.
    pub cooldown: Option<u64>,
    /// The subscription that pays for it.
    pub subscription: Option<String>,
}

/// Dates each boost by the subscription that pays for it, but one whose end
/// Discord gave with it. Behind on its payment or paused, no date is sure:
/// none is given.
pub fn date(slots: &mut [BoostSlot], subscriptions: &[Subscription]) {
    for slot in slots {
        if slot.term != Term::Unknown {
            continue;
        }
        let paying = subscriptions
            .iter()
            .find(|each| Some(&each.id) == slot.subscription.as_ref());
        let Some((paying, until)) = paying.and_then(|each| Some((each, each.ends?))) else {
            continue;
        };
        slot.term = match paying.status {
            _ if slot.canceled || paying.status == Status::Canceled => Term::Ends(until),
            Status::Active if paying.elsewhere || paying.source.is_some() => Term::Renews(until),
            Status::Active => Term::Paid(until),
            _ => Term::Unknown,
        };
    }
}

/// The boosts in `GET /users/@me/guilds/premium/subscription-slots`'s
/// answer, or the one slot a cancel's answer is.
pub fn boost_slots(answer: &Value) -> Vec<BoostSlot> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(boost_slot)
        .collect()
}

pub fn boost_slot(found: &Value) -> Option<BoostSlot> {
    let applied = &found["premium_guild_subscription"];
    let guild = applied["guild_id"]
        .as_str()
        .filter(|_| applied["ended"].as_bool() != Some(true))
        .map(str::to_owned);
    Some(BoostSlot {
        id: found["id"].as_str()?.to_owned(),
        since: guild
            .as_ref()
            .and(applied["id"].as_str())
            .map(snowflake_ms)
            .filter(|at| *at > 0),
        // One taken off its server ended there, not in its slot.
        term: guild
            .as_ref()
            .and(applied["ends_at"].as_str())
            .and_then(iso_ms)
            .map_or(Term::Unknown, Term::Ends),
        guild,
        canceled: found["canceled"].as_bool().unwrap_or(false),
        cooldown: found["cooldown_ends_at"].as_str().and_then(iso_ms),
        subscription: found["subscription_id"].as_str().map(str::to_owned),
    })
}

/// A gift this account may give, as `GET /users/@me/entitlements/gifts`
/// lists its entitlements: what it grants, the plan for a subscription's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Giftable {
    pub sku: String,
    pub plan: Option<String>,
    /// The SKU's name, when Discord sends it or it's Nitro's.
    pub name: Option<String>,
    /// A subscription's length: months (1) or years (2), and how many.
    pub interval: Option<(u8, u32)>,
}

/// The gifts in `GET /users/@me/entitlements/gifts`'s answer, one an
/// entitlement; one already given away or used left out.
pub fn giftables(answer: &Value) -> Vec<Giftable> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter(|found| found["consumed"].as_bool() != Some(true))
        .filter(|found| found["deleted"].as_bool() != Some(true))
        .filter_map(|found| {
            let sku = found["sku_id"].as_str()?.to_owned();
            let plan = &found["subscription_plan"];
            let interval = plan["interval"]
                .as_u64()
                .and_then(|interval| u8::try_from(interval).ok())
                .map(|interval| {
                    let count = plan["interval_count"].as_u64().unwrap_or(1);
                    (interval, u32::try_from(count).unwrap_or(1))
                });
            Some(Giftable {
                name: found["sku"]["name"]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .or_else(|| sku_name(&sku))
                    .map(str::to_owned),
                plan: plan["id"]
                    .as_str()
                    .or(found["subscription_plan_id"].as_str())
                    .map(str::to_owned),
                sku,
                interval,
            })
        })
        .collect()
}

/// The names of Discord's own SKUs a gift can be of.
pub fn sku_name(sku: &str) -> Option<&'static str> {
    match sku {
        "521847234246082599" => Some("Nitro"),
        "521846918637420545" => Some("Nitro Classic"),
        "978380684370378762" => Some("Nitro Basic"),
        _ => None,
    }
}

/// A gift link this account made, as `GET /users/@me/entitlements/gift-codes`
/// lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiftCode {
    pub code: String,
    pub sku: String,
    pub plan: Option<String>,
    pub uses: u64,
    pub max_uses: u64,
    /// When the link stops working, in Unix milliseconds.
    pub expires: Option<u64>,
}

impl GiftCode {
    /// Whether it can still be redeemed at `now`: not used up, not
    /// expired.
    pub fn open(&self, now: u64) -> bool {
        self.uses < self.max_uses && self.expires.is_none_or(|expires| expires > now)
    }
}

/// The links in `GET /users/@me/entitlements/gift-codes`'s answer.
pub fn gift_codes(answer: &Value) -> Vec<GiftCode> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(gift_code)
        .collect()
}

/// A link, as the list and `POST /users/@me/entitlements/gift-codes` give it.
pub fn gift_code(found: &Value) -> Option<GiftCode> {
    Some(GiftCode {
        code: found["code"].as_str()?.to_owned(),
        sku: found["sku_id"].as_str()?.to_owned(),
        plan: found["subscription_plan_id"]
            .as_str()
            .or(found["subscription_plan"]["id"].as_str())
            .map(str::to_owned),
        uses: found["uses"].as_u64().unwrap_or(0),
        max_uses: found["max_uses"].as_u64().unwrap_or(1),
        expires: found["expires_at"].as_str().and_then(iso_ms),
    })
}

/// One kind of gift on Gift Inventory: what it grants, how many of it this
/// account has, and the links made for it that still work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gifts {
    pub sku: String,
    pub plan: Option<String>,
    pub name: Option<String>,
    pub interval: Option<(u8, u32)>,
    pub copies: usize,
    pub codes: Vec<GiftCode>,
}

/// The gifts by kind, in the order they first come, each with its links
/// that still work at `now`.
pub fn gifts(giftables: Vec<Giftable>, codes: Vec<GiftCode>, now: u64) -> Vec<Gifts> {
    let mut kinds: Vec<Gifts> = Vec::new();
    for gift in giftables {
        match kinds
            .iter_mut()
            .find(|kind| kind.sku == gift.sku && kind.plan == gift.plan)
        {
            Some(kind) => kind.copies += 1,
            None => kinds.push(Gifts {
                sku: gift.sku,
                plan: gift.plan,
                name: gift.name,
                interval: gift.interval,
                copies: 1,
                codes: Vec::new(),
            }),
        }
    }
    for code in codes.into_iter().filter(|code| code.open(now)) {
        if let Some(kind) = kinds
            .iter_mut()
            .find(|kind| kind.sku == code.sku && kind.plan == code.plan)
        {
            kind.codes.push(code);
        }
    }
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_each_boost_where_it_is_and_its_cooldown() {
        let answer = json!([
            {"id": "11", "subscription_id": "1", "canceled": false,
             "cooldown_ends_at": "2026-12-09T10:00:00+00:00",
             "premium_guild_subscription": {"id": "1315132642890350602", "guild_id": "42",
                 "user_id": "7", "ended": false, "pause_ends_at": null}},
            {"id": "12", "subscription_id": "1", "canceled": true, "cooldown_ends_at": null,
             "premium_guild_subscription": null},
            {"id": "13", "subscription_id": "1", "canceled": false, "cooldown_ends_at": null,
             "premium_guild_subscription": {"id": "9", "guild_id": "43", "ended": true}},
            {"subscription_id": "1"},
        ]);
        let found = boost_slots(&answer);
        assert_eq!(found.len(), 3, "a slot without an id left out");
        assert_eq!(found[0].guild.as_deref(), Some("42"));
        assert!(found[0].since.is_some_and(|at| at > 1_700_000_000_000));
        assert_eq!(found[0].cooldown, iso_ms("2026-12-09T10:00:00+00:00"));
        assert!(found[1].canceled && found[1].guild.is_none());
        assert_eq!(found[2].guild, None, "an ended boost is unused");
    }

    #[test]
    fn a_boost_ends_renews_or_is_paid_until_as_its_subscription_says() {
        const END: &str = "2027-01-20T10:00:00+00:00";
        let slot = |id: &str, subscription: &str, canceled: bool| {
            json!({"id": id, "subscription_id": subscription, "canceled": canceled,
                   "cooldown_ends_at": null, "premium_guild_subscription": null})
        };
        let mut given = slot("6", "1", false);
        given["premium_guild_subscription"] = json!({"id": "9", "guild_id": "42", "ended": false, "ends_at": "2027-01-02T10:00:00+00:00"});
        let mut left = slot("7", "none", false);
        left["premium_guild_subscription"] = json!({"id": "9", "guild_id": "42", "ended": true, "ends_at": "2026-01-02T10:00:00+00:00"});
        let mut slots = boost_slots(&json!([
            slot("1", "1", false),
            slot("2", "1", true),
            slot("3", "2", false),
            slot("4", "3", false),
            slot("5", "4", false),
            given,
            left,
        ]));
        let paying = |id: &str, status: u64, source: Value| {
            json!({"id": id, "type": 1, "status": status, "payment_gateway": 1,
                   "payment_source_id": source, "current_period_end": END, "items": []})
        };
        let subscriptions = crate::billing::subscriptions(&json!([
            paying("1", 1, json!("5")),
            paying("2", 3, json!("5")),
            paying("3", 1, Value::Null),
            paying("4", 2, json!("5")),
        ]));
        date(&mut slots, &subscriptions);
        let end = iso_ms(END).expect("a date");
        let terms: Vec<Term> = slots.iter().map(|slot| slot.term).collect();
        assert_eq!(
            terms,
            [
                Term::Renews(end),
                Term::Ends(end),
                Term::Ends(end),
                Term::Paid(end),
                Term::Unknown,
                Term::Ends(iso_ms("2027-01-02T10:00:00+00:00").expect("a date")),
                Term::Unknown,
            ],
            "renewed; canceled; its subscription canceled; nothing to pay with; \
             behind on its payment; its own end; no longer on its server"
        );
        let mut alone = boost_slots(&json!([slot("1", "1", true)]));
        date(&mut alone, &[]);
        assert_eq!(alone[0].term, Term::Unknown, "no date is made up");
    }

    #[test]
    fn groups_gifts_by_kind_with_their_open_links() {
        let entitlement = |plan: &str| {
            json!({"id": "1", "sku_id": "521847234246082599", "type": 6,
                   "subscription_plan": {"id": plan, "name": "Nitro Monthly",
                       "interval": 1, "interval_count": 1, "sku_id": "521847234246082599"}})
        };
        let answer = json!([
            entitlement("511651880837840896"),
            entitlement("511651880837840896"),
            entitlement("511651885459963904"),
            {"id": "2", "sku_id": "5", "consumed": true},
        ]);
        let codes = gift_codes(&json!([
            {"code": "open", "sku_id": "521847234246082599",
             "subscription_plan_id": "511651880837840896", "uses": 0, "max_uses": 1,
             "expires_at": "2099-01-01T00:00:00+00:00"},
            {"code": "used", "sku_id": "521847234246082599",
             "subscription_plan_id": "511651880837840896", "uses": 1, "max_uses": 1},
            {"code": "old", "sku_id": "521847234246082599",
             "subscription_plan_id": "511651880837840896", "uses": 0, "max_uses": 1,
             "expires_at": "2001-01-01T00:00:00+00:00"},
        ]));
        let found = gifts(giftables(&answer), codes, 1_800_000_000_000);
        assert_eq!(found.len(), 2, "the used one left out");
        assert_eq!(found[0].copies, 2);
        assert_eq!(found[0].name.as_deref(), Some("Nitro"));
        assert_eq!(found[0].interval, Some((1, 1)));
        let open: Vec<&str> = found[0]
            .codes
            .iter()
            .map(|code| code.code.as_str())
            .collect();
        assert_eq!(open, ["open"], "used and expired links left out");
        assert!(found[1].codes.is_empty());
    }
}
