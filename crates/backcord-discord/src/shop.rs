//! Discord's Shop, as its desktop client (Phoenix) shows and sells it: the
//! catalog (`GET /collectibles-categories/v2`), what this account owns
//! (`GET /users/@me/collectibles-purchases`), its Orbs
//! (`GET /users/@me/virtual-currency/balance`) and saved payment methods
//! (`GET /users/@me/billing/payment-sources`); the price Discord would
//! charge, taxes and all (`GET /store/skus/{sku}/purchase`), the purchase
//! itself (`POST /store/skus/{sku}/purchase`) and a claim with Orbs
//! (`POST /virtual-currency/skus/{sku}/redeem`). BACKCORD never sees or keeps
//! card data: Discord names a saved method by its brand and last four digits,
//! and a new one is added on Discord's own billing page. See
//! docs/discord/shop.md.

use std::collections::HashSet;

use serde_json::{Value, json};

/// The currency Discord prices Orbs in.
pub const ORBS: &str = "discord_orb";

/// Discord's `type` of a collectible product.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProductKind {
    Decoration,
    Effect,
    Nameplate,
    Frame,
    Bundle,
    /// Anything else the shop sells, such as Nitro credit.
    Other,
}

impl ProductKind {
    fn of(kind: Option<u64>) -> Self {
        match kind {
            Some(0) => Self::Decoration,
            Some(1) => Self::Effect,
            Some(2) => Self::Nameplate,
            Some(3) => Self::Frame,
            Some(1000) => Self::Bundle,
            _ => Self::Other,
        }
    }
}

/// A price in a currency's smallest unit: cents, or whole Orbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Price {
    pub amount: u64,
    /// Lower-case ISO 4217, or [`ORBS`].
    pub currency: String,
    pub exponent: u8,
}

impl Price {
    fn parse(price: &Value) -> Option<Self> {
        Some(Self {
            amount: price["amount"].as_u64()?,
            currency: price["currency"].as_str()?.to_ascii_lowercase(),
            exponent: price["exponent"]
                .as_u64()
                .or_else(|| price["currency_exponent"].as_u64())
                .and_then(|exponent| u8::try_from(exponent).ok())
                .unwrap_or(2),
        })
    }
}

/// What a product costs at one of Discord's premium tiers: in money, in
/// Orbs when it can be claimed with them, and in money per saved payment
/// method, whose currency may differ from the country's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tier {
    pub money: Option<Price>,
    pub orbs: Option<u64>,
    pub by_source: Vec<(String, Price)>,
}

impl Tier {
    pub(crate) fn parse(tier: &Value) -> Self {
        let mut found = Self::default();
        for price in tier["country_prices"]["prices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Price::parse)
        {
            if price.currency == ORBS {
                found.orbs.get_or_insert(price.amount);
            } else if found.money.is_none() {
                found.money = Some(price);
            }
        }
        if let Some(sources) = tier["payment_source_prices"].as_object() {
            for (source, prices) in sources {
                let price = prices
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Price::parse)
                    .find(|price| price.currency != ORBS);
                if let Some(price) = price {
                    found.by_source.push((source.clone(), price));
                }
            }
        }
        found
    }

    /// The price charged through the saved method `source`, else the
    /// country's.
    pub fn money_for(&self, source: Option<&str>) -> Option<&Price> {
        source
            .and_then(|source| {
                self.by_source
                    .iter()
                    .find(|(id, _)| id == source)
                    .map(|(_, price)| price)
            })
            .or(self.money.as_ref())
    }
}

/// A product of the shop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    /// The SKU it's bought by.
    pub sku: String,
    pub kind: ProductKind,
    pub name: String,
    pub summary: String,
    /// The things it gives, with what a preview draws them from.
    pub items: Vec<crate::wardrobe::Item>,
    /// A bundle's own picture, from its preview assets.
    pub picture: Option<String>,
    /// Its moving version, which Discord's Shop plays: `fg_animated`, else
    /// `fg_video` (a WebM, its alpha kept, which BACKCORD decodes as a
    /// moving picture), else the background's. Discord's bundles have only
    /// `fg_video`.
    pub animated: Option<String>,
    /// Its prices without Nitro (Discord's premium tier 0) and with it.
    pub standard: Tier,
    pub nitro: Option<Tier>,
    /// Only Nitro members may buy it.
    pub nitro_only: bool,
    /// When it leaves the shop, in Unix milliseconds.
    pub ends: Option<u64>,
    /// Which of its group it is; none for one sold alone.
    pub variant: Option<Variant>,
}

/// What tells a product from the others of its group: one thing sold in
/// several colours, each bought by its own SKU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The group's SKU, the same for all of them.
    pub base: String,
    /// Its own word in the group, such as its colour's name.
    pub label: String,
    /// The colour Discord's Shop shows it by, 0xRRGGBB.
    pub colour: Option<u32>,
}

impl Variant {
    /// `product`'s, which Discord lists by itself, naming its group, or
    /// inside its `group`.
    fn parse(product: &Value, group: Option<&Value>) -> Option<Self> {
        let base = text(&product["base_variant_sku_id"])
            .or_else(|| text(&group?["sku_id"]))?
            .to_owned();
        Some(Self {
            base,
            label: text(&product["variant_label"])
                .or_else(|| text(&product["name"]))
                .unwrap_or_default()
                .to_owned(),
            colour: text(&product["variant_value"])
                .and_then(|value| value.trim().strip_prefix('#'))
                .filter(|hex| hex.len() == 6)
                .and_then(|hex| u32::from_str_radix(hex, 16).ok()),
        })
    }
}

/// A category of the shop: a collection, with the products it sells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub sku: String,
    pub name: String,
    pub summary: String,
    /// Sold only for Orbs.
    pub orbs_only: bool,
    pub ends: Option<u64>,
    /// Its banner's still, as wide as the Shop.
    pub banner: Option<String>,
    pub products: Vec<Product>,
}

/// The categories still sold in an answer from
/// `GET /collectibles-categories/v2` (`{categories: [...]}`, or the bare
/// array of the first version), in Discord's order.
pub fn catalog(answer: &Value, now_ms: u64) -> Vec<Category> {
    let categories = answer
        .as_array()
        .or_else(|| answer["categories"].as_array());
    categories
        .into_iter()
        .flatten()
        .filter_map(|category| {
            let ends = ends(category);
            if ends.is_some_and(|ends| ends <= now_ms) {
                return None;
            }
            let products: Vec<Product> = category["products"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|product| {
                    // A group of variants is sold as each of them.
                    match product["variants"].as_array() {
                        Some(variants) if !variants.is_empty() => variants
                            .iter()
                            .map(|variant| (variant, Some(product)))
                            .collect(),
                        _ => vec![(product, None)],
                    }
                })
                .filter_map(|(product, group)| self::product(product, group, now_ms))
                .collect();
            Some(Category {
                sku: category["sku_id"].as_str()?.to_owned(),
                name: text(&category["name"]).unwrap_or_default().to_owned(),
                summary: text(&category["summary"]).unwrap_or_default().to_owned(),
                orbs_only: category["is_orbs_exclusive"].as_bool() == Some(true),
                ends,
                banner: banner(category),
                products,
            })
        })
        .filter(|category| !category.products.is_empty())
        .collect()
}

/// A category's banner: the still of the first it has that is a picture's
/// secure address, the widest first.
fn banner(category: &Value) -> Option<String> {
    [
        "wide_banner_asset",
        "hero_banner_asset",
        "catalog_banner_asset",
    ]
    .into_iter()
    .filter_map(|asset| text(&category[asset]["static"]))
    .find(|url| url.starts_with("https://"))
    .map(str::to_owned)
}

fn product(product: &Value, group: Option<&Value>, now_ms: u64) -> Option<Product> {
    let sku = product["sku_id"].as_str()?.to_owned();
    let ends = ends(product);
    if ends.is_some_and(|ends| ends <= now_ms) {
        return None;
    }
    let prices = &product["prices"];
    // Discord's premium types: 0 is none, the rest Nitro's tiers; the
    // cheapest of those is the Nitro price.
    let nitro = prices.as_object().and_then(|tiers| {
        tiers
            .iter()
            .filter(|(tier, _)| tier.as_str() != "0")
            .map(|(_, tier)| Tier::parse(tier))
            .min_by_key(|tier| tier.money.as_ref().map_or(u64::MAX, |price| price.amount))
    });
    let mut items = crate::wardrobe::items_of(product);
    for bundled in product["bundled_products"].as_array().into_iter().flatten() {
        items.extend(crate::wardrobe::items_of(bundled));
    }
    let preview = &product["preview_assets"];
    Some(Product {
        sku,
        kind: ProductKind::of(product["type"].as_u64()),
        name: text(&product["name"]).unwrap_or_default().to_owned(),
        summary: text(&product["summary"]).unwrap_or_default().to_owned(),
        items,
        picture: text(&preview["fg_static"])
            .or_else(|| text(&preview["bg_static"]))
            .map(str::to_owned),
        animated: ["fg_animated", "fg_video", "bg_animated", "bg_video"]
            .into_iter()
            .find_map(|asset| text(&preview[asset]))
            .map(str::to_owned),
        standard: Tier::parse(&prices["0"]),
        nitro,
        nitro_only: product["premium_type"]
            .as_u64()
            .is_some_and(|tier| tier > 0),
        ends,
        variant: Variant::parse(product, group),
    })
}

fn ends(value: &Value) -> Option<u64> {
    value["unpublished_at"]
        .as_str()
        .and_then(crate::message::iso_ms)
}

/// The SKUs this account owns in an answer from
/// `GET /users/@me/collectibles-purchases`: each product's, its items' and its
/// bundled products', so a bundle and what it gives both count.
pub fn owned(answer: &Value) -> HashSet<String> {
    fn walk(product: &Value, found: &mut HashSet<String>) {
        if let Some(sku) = product["sku_id"].as_str() {
            found.insert(sku.to_owned());
        }
        for item in product["items"].as_array().into_iter().flatten() {
            if let Some(sku) = item["sku_id"].as_str() {
                found.insert(sku.to_owned());
            }
        }
        for inner in ["bundled_products", "variants"] {
            for product in product[inner].as_array().into_iter().flatten() {
                walk(product, found);
            }
        }
    }
    let mut found = HashSet::new();
    let products = answer.as_array().or_else(|| answer["purchases"].as_array());
    for product in products.into_iter().flatten() {
        walk(product, &mut found);
    }
    found
}

/// The Orbs in an answer from `GET /users/@me/virtual-currency/balance`.
pub fn balance(answer: &Value) -> Option<u64> {
    answer["balance"].as_u64()
}

/// A saved payment method, as far as Discord tells its own client: never a
/// card's number, only its brand and last four digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentSource {
    pub id: String,
    /// Discord's `type`: 1 a card, 2 PayPal, and others.
    pub kind: u64,
    pub brand: Option<String>,
    pub last_4: Option<String>,
    pub email: Option<String>,
    /// Discord can no longer charge it.
    pub invalid: bool,
    pub default: bool,
}

/// The payment methods in an answer from
/// `GET /users/@me/billing/payment-sources`, the default first.
pub fn payment_sources(answer: &Value) -> Vec<PaymentSource> {
    let mut sources: Vec<PaymentSource> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter(|source| source["deleted_at"].is_null())
        .filter_map(|source| {
            Some(PaymentSource {
                id: source["id"].as_str()?.to_owned(),
                kind: source["type"].as_u64().unwrap_or(0),
                brand: text(&source["brand"]).map(str::to_owned),
                last_4: text(&source["last_4"]).map(str::to_owned),
                email: text(&source["email"]).map(str::to_owned),
                invalid: source["invalid"].as_bool() == Some(true),
                default: source["default"].as_bool() == Some(true),
            })
        })
        .collect();
    sources.sort_by_key(|source| !source.default);
    sources
}

/// What Discord would charge for a purchase, from its preview
/// (`GET /store/skus/{sku}/purchase`): the subtotal, the taxes and the total,
/// in a currency's smallest unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invoice {
    pub subtotal: i64,
    pub tax: i64,
    pub total: i64,
    pub currency: String,
    /// The taxes are part of the subtotal, as in Europe.
    pub tax_inclusive: bool,
}

/// The invoice in a preview's answer; none without a total and a currency,
/// which a purchase can't be confirmed without.
pub fn invoice(answer: &Value) -> Option<Invoice> {
    let total = answer["total"].as_i64()?;
    Some(Invoice {
        subtotal: answer["subtotal"].as_i64().unwrap_or(total),
        tax: answer["tax"].as_i64().unwrap_or(0),
        total,
        currency: answer["currency"].as_str()?.to_ascii_lowercase(),
        tax_inclusive: answer["tax_inclusive"].as_bool() == Some(true),
    })
}

/// The body of `POST /store/skus/{sku}/purchase`, as Discord's client sends
/// it for a collectible: the method and the amount and currency the
/// person saw, so Discord refuses rather than charge another price; this
/// device's `purchase_token`; and the checkout's `load_id`, by which Discord
/// tells a purchase sent twice. A gift names its recipient.
pub fn purchase_body(
    source: &str,
    amount: i64,
    currency: &str,
    gift_to: Option<&str>,
    purchase_token: &str,
    load_id: &str,
) -> Value {
    let mut body = json!({
        "payment_source_id": source,
        "payment_source_token": null,
        "expected_amount": amount,
        "expected_currency": currency,
        "gift": gift_to.is_some(),
        "purchase_token": purchase_token,
        "load_id": load_id,
    });
    if let Some(recipient) = gift_to {
        body["gift_info_options"] = json!({"recipient_id": recipient});
    }
    body
}

/// How a purchase went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Discord took it; a gift's code, for its link.
    Done { gift_code: Option<String> },
    /// The bank asks to confirm the payment (3-D Secure), which only
    /// Discord's own pages can do: where Discord said to go, if it did.
    Authenticate { url: Option<String> },
    /// Discord refused, with its reason: nothing was charged.
    Refused(String),
    /// It never went, or was held back before Discord looked at it: nothing
    /// of this try was charged, but a try before it with the same
    /// checkout's id may still have been, so that id stays.
    Unsent(String),
    /// No answer came, such as when the connection dropped: whether Discord
    /// took it is unknown, and the same checkout's id goes with a next try,
    /// so Discord charges it once at most.
    Unsure(String),
}

/// A refusal of a purchase, with Discord's answer, for [`outcome`].
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub body: Value,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.body["message"].as_str() {
            Some(message) => write!(f, "Discord refused: {message}"),
            None => write!(f, "Discord answered {}.", self.status),
        }
    }
}

impl std::error::Error for Refusal {}

/// What a purchase's answer means: a success's body, or a refusal's.
pub fn outcome(answer: Result<&Value, &Refusal>) -> Outcome {
    let refusal = match answer {
        Ok(body) => {
            return Outcome::Done {
                gift_code: text(&body["gift_code"]).map(str::to_owned),
            };
        }
        Err(refusal) => refusal,
    };
    let body = &refusal.body;
    // A payment waiting for the bank names itself; Discord's client then
    // confirms it with the bank's own page.
    if body["payment_id"].is_string() || body["payment_id"].is_u64() {
        return Outcome::Authenticate {
            url: redirect(body).map(str::to_owned),
        };
    }
    // Discord failing to answer isn't a refusal: it may have charged.
    if refusal.status >= 500 {
        return Outcome::Unsure(refusal.to_string());
    }
    Outcome::Refused(refusal.to_string())
}

/// A page Discord's answer sends the person to, anywhere in it, when it's
/// a secure web address.
fn redirect(body: &Value) -> Option<&str> {
    match body {
        Value::Object(fields) => fields.iter().find_map(|(key, value)| match value {
            Value::String(url) if key.ends_with("redirect_url") || key == "url" => {
                url.starts_with("https://").then_some(url.as_str())
            }
            Value::Object(_) => redirect(value),
            _ => None,
        }),
        _ => None,
    }
}

/// A new identifier for a checkout, as Discord's client makes one: a random
/// UUID, version 4.
pub fn checkout_id() -> String {
    const VERSION: u128 = 0xf << 76;
    const VARIANT: u128 = 0xc << 60;
    let bits = (rand::random::<u128>() & !VERSION & !VARIANT) | (0x4 << 76) | (0x8 << 60);
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The shop as its pages open, from [`crate::service::Discord::shop`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shop {
    pub categories: Vec<Category>,
    pub owned: HashSet<String>,
    pub orbs: Option<u64>,
    pub sources: Vec<PaymentSource>,
}

/// A text field that may be missing, null or empty.
fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tier(prices: Value) -> Value {
        json!({"country_prices": {"country_code": "IT", "prices": prices}})
    }

    #[test]
    fn reads_the_catalog_with_its_prices_in_money_and_orbs() {
        let answer = json!({"categories": [
            {"sku_id": "1", "name": "Old", "unpublished_at": "2020-01-01T00:00:00+00:00",
             "products": [{"sku_id": "9", "type": 0, "items": [{"type": 0, "sku_id": "9"}]}]},
            {"sku_id": "2", "name": "Spooky", "summary": "Boo", "is_orbs_exclusive": false,
             "products": [
                {"sku_id": "10", "type": 0, "name": "Ghost", "summary": "A ghost",
                 "items": [{"type": 0, "sku_id": "10", "asset": "a_ghost"}],
                 "prices": {
                    "0": tier(json!([{"amount": 599, "currency": "eur", "exponent": 2},
                                     {"amount": 1200, "currency": "discord_orb", "exponent": 0}])),
                    "2": tier(json!([{"amount": 399, "currency": "eur", "exponent": 2}])),
                 }},
                {"sku_id": "11", "type": 1000, "name": "Bundle",
                 "preview_assets": {"fg_static": "https://cdn.discordapp.com/b.png",
                                    "fg_video": "https://cdn.discordapp.com/b.webm",
                                    "bg_animated": "https://cdn.discordapp.com/b-moving.png"},
                 "bundled_products": [{"sku_id": "12", "type": 2,
                    "items": [{"type": 2, "sku_id": "12", "asset": "nameplates/x/"}]}],
                 "premium_type": 2,
                 "prices": {"0": {"country_prices": {"prices": [{"amount": 999, "currency": "usd", "exponent": 2}]},
                                  "payment_source_prices": {"77": [{"amount": 899, "currency": "eur", "exponent": 2}]}}}},
                {"sku_id": "13", "type": 2000, "variants": [
                    {"sku_id": "14", "type": 2, "name": "Blue", "items": [{"type": 2, "sku_id": "14"}]},
                    {"sku_id": "15", "type": 2, "name": "Red", "items": [{"type": 2, "sku_id": "15"}]}]},
             ]},
        ]});
        let catalog = catalog(&answer, 1_700_000_000_000);
        assert_eq!(catalog.len(), 1, "a category no longer sold is left out");
        let spooky = &catalog[0];
        assert_eq!(
            (spooky.name.as_str(), spooky.summary.as_str()),
            ("Spooky", "Boo")
        );
        let skus: Vec<_> = spooky.products.iter().map(|p| p.sku.as_str()).collect();
        assert_eq!(skus, ["10", "11", "14", "15"], "variants are sold each");
        let ghost = &spooky.products[0];
        assert_eq!(ghost.kind, ProductKind::Decoration);
        assert_eq!(ghost.standard.money.as_ref().unwrap().amount, 599);
        assert_eq!(ghost.standard.orbs, Some(1200));
        assert_eq!(
            ghost.nitro.as_ref().unwrap().money.as_ref().unwrap().amount,
            399
        );
        assert!(!ghost.nitro_only);
        let bundle = &spooky.products[1];
        assert_eq!(bundle.kind, ProductKind::Bundle);
        assert!(bundle.nitro_only);
        assert_eq!(
            bundle.picture.as_deref(),
            Some("https://cdn.discordapp.com/b.png")
        );
        assert_eq!(
            bundle.animated.as_deref(),
            Some("https://cdn.discordapp.com/b.webm"),
            "its foreground's video, as Discord's bundles have it"
        );
        assert_eq!(ghost.animated, None);
        assert_eq!(bundle.items.len(), 1, "a bundle previews what it gives");
        assert_eq!(
            bundle.standard.money_for(Some("77")).unwrap().currency,
            "eur"
        );
        assert_eq!(
            bundle.standard.money_for(Some("78")).unwrap().currency,
            "usd"
        );
        assert_eq!(bundle.standard.orbs, None);
    }

    /// Every colour of one thing was a card of its own, with nothing to say
    /// they were one; and a category's banner wasn't read.
    #[test]
    fn reads_which_group_a_variant_is_of_and_a_categorys_banner() {
        let answer = json!({"categories": [
            {"sku_id": "1", "name": "Spooky",
             "hero_banner_asset": {"static": "https://cdn.discordapp.com/hero.png"},
             "wide_banner_asset": {"static": "http://plain/wide.png", "animated": null},
             "products": [
                {"sku_id": "10", "type": 0, "name": "Ghost (Blue)", "base_variant_sku_id": "9",
                 "variant_label": "Blue", "variant_value": "#0A1BFF"},
                {"sku_id": "11", "type": 0, "name": "Ghost (Odd)", "base_variant_sku_id": "9",
                 "variant_label": "Odd", "variant_value": "striped"},
                {"sku_id": "12", "type": 0, "name": "Alone", "base_variant_sku_id": null},
                {"sku_id": "13", "type": 2000, "variants": [
                    {"sku_id": "14", "type": 2, "name": "Red"}]}]},
            {"sku_id": "2", "name": "Bare", "wide_banner_asset": null,
             "products": [{"sku_id": "20", "type": 0, "name": "Plain"}]},
        ]});
        let catalog = catalog(&answer, 0);
        assert_eq!(
            catalog[0].banner.as_deref(),
            Some("https://cdn.discordapp.com/hero.png"),
            "the first that's a secure address"
        );
        assert_eq!(catalog[1].banner, None);
        let variant = |base: &str, label: &str, colour| {
            Some(Variant {
                base: base.into(),
                label: label.into(),
                colour,
            })
        };
        let found: Vec<_> = catalog[0]
            .products
            .iter()
            .map(|product| product.variant.clone())
            .collect();
        assert_eq!(
            found,
            [
                variant("9", "Blue", Some(0x000A_1BFF)),
                variant("9", "Odd", None),
                None,
                variant("13", "Red", None),
            ]
        );
    }

    #[test]
    fn owns_a_bundle_and_what_it_gives() {
        let owned = owned(&json!([
            {"sku_id": "11", "items": [], "bundled_products": [
                {"sku_id": "12", "items": [{"type": 2, "sku_id": "12"}]}]},
            {"sku_id": "20", "items": [{"type": 0, "sku_id": "20"}]},
        ]));
        for sku in ["11", "12", "20"] {
            assert!(owned.contains(sku), "{sku}");
        }
        assert!(!owned.contains("10"));
    }

    #[test]
    fn names_payment_methods_without_card_numbers_the_default_first() {
        let sources = payment_sources(&json!([
            {"id": "1", "type": 2, "email": "a@b.c", "invalid": false, "default": false},
            {"id": "2", "type": 1, "brand": "visa", "last_4": "4242", "expires_month": 1,
             "expires_year": 2030, "invalid": false, "default": true},
            {"id": "3", "type": 1, "brand": "visa", "last_4": "0000", "invalid": true},
            {"id": "4", "type": 1, "deleted_at": "2024-01-01T00:00:00+00:00"},
        ]));
        let ids: Vec<_> = sources.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["2", "1", "3"]);
        assert_eq!(sources[0].last_4.as_deref(), Some("4242"));
        assert!(sources[2].invalid);
        assert_eq!(balance(&json!({"balance": 1400})), Some(1400));
    }

    #[test]
    fn a_preview_says_the_total_with_taxes() {
        let found = invoice(&json!({"subtotal": 599, "tax": 132, "total": 731,
            "currency": "EUR", "tax_inclusive": false}))
        .unwrap();
        assert_eq!((found.subtotal, found.tax, found.total), (599, 132, 731));
        assert_eq!(found.currency, "eur");
        assert_eq!(
            invoice(&json!({"subtotal": 599})),
            None,
            "no total, no purchase"
        );
    }

    #[test]
    fn a_purchase_says_what_the_person_saw_and_who_it_is_for() {
        let body = purchase_body("2", 731, "eur", Some("99"), "token", "load");
        assert_eq!(body["payment_source_id"], "2");
        assert_eq!(body["expected_amount"], 731);
        assert_eq!(body["expected_currency"], "eur");
        assert_eq!(body["gift"], true);
        assert_eq!(body["gift_info_options"]["recipient_id"], "99");
        assert_eq!(body["purchase_token"], "token");
        assert_eq!(body["load_id"], "load");
        let own = purchase_body("2", 731, "eur", None, "token", "load");
        assert_eq!(own["gift"], false);
        assert!(own.get("gift_info_options").is_none());
    }

    #[test]
    fn a_payment_the_bank_must_confirm_goes_to_discords_page() {
        let refusal = |body: Value| Refusal { status: 400, body };
        assert_eq!(
            outcome(Ok(&json!({"entitlements": [], "gift_code": "abc"}))),
            Outcome::Done {
                gift_code: Some("abc".into())
            }
        );
        assert_eq!(
            outcome(Err(&refusal(
                json!({"code": 100027, "message": "Authentication required",
                "payment_id": "5", "payment_redirect_context": {"redirect_url": "https://pay.example/3ds"}})
            ))),
            Outcome::Authenticate {
                url: Some("https://pay.example/3ds".into())
            }
        );
        assert_eq!(
            outcome(Err(&refusal(
                json!({"payment_id": "5", "redirect_url": "http://plain"})
            ))),
            Outcome::Authenticate { url: None },
            "only a secure page opens"
        );
        assert_eq!(
            outcome(Err(&refusal(
                json!({"code": 100011, "message": "The price changed"})
            ))),
            Outcome::Refused("Discord refused: The price changed".into())
        );
    }

    /// Taken as a refusal, a next Buy was a new purchase: charged twice when
    /// Discord had taken the first.
    #[test]
    fn a_server_error_leaves_a_purchase_unsure() {
        let failed = Refusal {
            status: 503,
            body: Value::Null,
        };
        assert!(matches!(outcome(Err(&failed)), Outcome::Unsure(_)));
    }

    #[test]
    fn a_checkout_id_is_a_version_4_uuid() {
        let id = checkout_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"), "{id}");
        assert_ne!(id, checkout_id());
    }
}
