//! An app's store, as a premium button opens it: the SKU it offers, read
//! from Discord's published listing (`GET
//! /store/published-listings/skus/{sku}`), with its name, summary, app and
//! price. A one-time purchase (a durable or consumable SKU) is bought
//! through the same checkout as the Shop's (`/store/skus/{sku}/purchase`);
//! a subscription isn't, and opens in Discord instead. See "App purchases"
//! in docs/discord/shop.md.

use serde_json::Value;

/// What a SKU is, by Discord's `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 2: kept once bought.
    Durable,
    /// 3: used up, and bought again.
    Consumable,
    /// 5: paid for every month.
    Subscription,
    Other(u64),
}

/// A price in a currency's smallest unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Price {
    pub amount: i64,
    pub currency: String,
    pub exponent: u8,
}

/// A SKU of an app's store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSku {
    pub id: String,
    pub application: String,
    pub app_name: String,
    /// The app's icon's address, if it has one.
    pub app_icon: Option<String>,
    pub name: String,
    pub summary: String,
    pub kind: Kind,
    pub price: Option<Price>,
}

impl AppSku {
    /// Whether it's bought once, at a price, through the checkout.
    pub fn one_time(&self) -> bool {
        matches!(self.kind, Kind::Durable | Kind::Consumable) && self.price.is_some()
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

/// A published listing's SKU, if it has one.
pub fn listing(answer: &Value) -> Option<AppSku> {
    let sku = &answer["sku"];
    let id = text(&sku["id"])?.to_owned();
    let app = &sku["application"];
    let application = text(&sku["application_id"])
        .or_else(|| text(&app["id"]))?
        .to_owned();
    let app_icon = text(&app["icon"]).map(|icon| {
        format!("https://cdn.discordapp.com/app-icons/{application}/{icon}.png?size=64")
    });
    let kind = match sku["type"].as_u64().unwrap_or(0) {
        2 => Kind::Durable,
        3 => Kind::Consumable,
        5 => Kind::Subscription,
        other => Kind::Other(other),
    };
    let price = sku["price"]["amount"].as_i64().map(|amount| Price {
        amount,
        currency: text(&sku["price"]["currency"])
            .unwrap_or("usd")
            .to_lowercase(),
        exponent: sku["price"]["exponent"]
            .as_u64()
            .and_then(|exponent| u8::try_from(exponent).ok())
            .unwrap_or(2),
    });
    Some(AppSku {
        id,
        app_name: text(&app["name"]).unwrap_or_default().to_owned(),
        app_icon,
        application,
        name: text(&sku["name"]).unwrap_or_default().to_owned(),
        summary: text(&answer["summary"])
            .or_else(|| text(&answer["description"]))
            .unwrap_or_default()
            .to_owned(),
        kind,
        price,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_listings_sku_its_app_and_its_price() {
        let answer = json!({
            "id": "9", "summary": "Twenty more dice.",
            "sku": {"id": "5", "type": 2, "application_id": "7", "name": "Dice Pack",
                    "application": {"id": "7", "name": "Dicey", "icon": "abc"},
                    "price": {"amount": 199, "currency": "EUR"}}
        });
        let sku = listing(&answer).unwrap();
        assert_eq!(sku.name, "Dice Pack");
        assert_eq!(sku.app_name, "Dicey");
        assert_eq!(
            sku.app_icon.as_deref(),
            Some("https://cdn.discordapp.com/app-icons/7/abc.png?size=64")
        );
        assert_eq!(
            sku.price,
            Some(Price {
                amount: 199,
                currency: "eur".into(),
                exponent: 2
            })
        );
        assert!(sku.one_time());
        let monthly = json!({"sku": {"id": "6", "type": 5, "application_id": "7",
                                     "price": {"amount": 499, "currency": "usd"}}});
        assert!(!listing(&monthly).unwrap().one_time(), "a subscription");
        assert!(listing(&json!({"sku": {}})).is_none());
    }
}
