//! Discord's Shop as BACKCORD shows it: the catalog, what this account
//! owns, its Orbs and saved payment methods, and what the window asks of
//! Discord to buy. See docs/discord/shop.md.

use std::collections::HashSet;

use super::{Collectible, CollectibleKind, ProfileEffect};

/// The currency Discord prices Orbs in.
pub const ORBS: &str = "discord_orb";

/// A price in a currency's smallest unit: cents, or whole Orbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopPrice {
    pub amount: u64,
    /// Lower-case ISO 4217.
    pub currency: String,
    pub exponent: u8,
}

/// What a product costs at a premium tier, in money and in Orbs, and in
/// money per saved payment method.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShopTier {
    pub money: Option<ShopPrice>,
    pub orbs: Option<u64>,
    pub by_source: Vec<(String, ShopPrice)>,
}

impl ShopTier {
    /// The price charged through the saved method `source`, else the
    /// country's.
    pub fn money_for(&self, source: Option<&str>) -> Option<&ShopPrice> {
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

/// What a product of the shop is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShopKind {
    Decoration,
    Effect,
    Nameplate,
    Frame,
    Bundle,
    Other,
}

/// A product of the shop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopProduct {
    /// The SKU it's bought by.
    pub sku: String,
    pub kind: ShopKind,
    pub name: String,
    pub summary: String,
    /// What it gives, for its preview and for wearing it.
    pub items: Vec<Collectible>,
    /// A bundle's own picture.
    pub picture: Option<String>,
    /// That picture's moving version, which Discord's Shop plays.
    pub animated: Option<String>,
    pub standard: ShopTier,
    pub nitro: Option<ShopTier>,
    /// Only Nitro members may buy it.
    pub nitro_only: bool,
    /// When it leaves the shop, in Unix milliseconds.
    pub ends: Option<u64>,
    /// Which of its group it is, as one thing sold in several colours; none
    /// for one sold alone.
    pub variant: Option<ShopVariant>,
}

/// What tells a product from the others of its group, each bought by its
/// own SKU: one card shows them all, a swatch each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopVariant {
    /// The group's SKU, the same for all of them.
    pub base: String,
    /// Its own word in the group, such as its colour's name.
    pub label: String,
    /// The colour of its swatch, 0xRRGGBB.
    pub colour: Option<u32>,
}

impl ShopProduct {
    /// Its prices for an account with Nitro or without.
    pub fn tier(&self, nitro: bool) -> &ShopTier {
        match &self.nitro {
            Some(tier) if nitro && tier.money.is_some() => tier,
            _ => &self.standard,
        }
    }

    /// The picture its card and dialogs preview it by: a bundle's own
    /// art, as Discord's Shop shows a bundle, else the still of its first
    /// item that has one.
    pub fn preview_picture(&self) -> Option<&str> {
        let own = self.picture.as_deref();
        if self.kind == ShopKind::Bundle && own.is_some() {
            return own;
        }
        self.items
            .iter()
            .find_map(|item| item.picture.as_deref())
            .or(own)
    }

    /// What may show in place of [`Self::preview_picture`] when that
    /// doesn't come: the stills of what it gives, in Discord's order, then
    /// its own art.
    pub fn stand_ins(&self) -> impl Iterator<Item = &str> {
        let preview = self.preview_picture();
        self.items
            .iter()
            .filter_map(|item| item.picture.as_deref())
            .chain(self.picture.as_deref())
            .filter(move |url| Some(*url) != preview)
    }

    /// The moving version of [`Self::preview_picture`], which plays while
    /// its card is in view and in its details: a
    /// decoration's or nameplate's `/animated` for its `/static` (or a
    /// decoration preset's `passthrough=true`), an APNG, and a bundle's
    /// own moving art (its WebM). None for a frame, whose layers are
    /// stills, nor for a profile effect, whose thumbnail is a still too:
    /// its layers play it ([`Self::effect`]).
    pub fn moving_picture(&self) -> Option<String> {
        let still = self.preview_picture()?;
        let Some(item) = self
            .items
            .iter()
            .find(|item| item.picture.as_deref() == Some(still))
        else {
            return self.animated.clone();
        };
        match item.kind {
            CollectibleKind::Decoration | CollectibleKind::Nameplate => moving_collectible(still),
            CollectibleKind::Effect | CollectibleKind::Frame => None,
        }
    }

    /// The layers that play a profile effect's preview over its still, as
    /// Discord's Shop plays one; none for anything else.
    pub fn effect(&self) -> Option<&ProfileEffect> {
        if self.kind != ShopKind::Effect {
            return None;
        }
        self.items
            .first()
            .filter(|item| item.kind == CollectibleKind::Effect)
            .and_then(|item| item.effect.as_ref())
            .filter(|effect| !effect.layers.is_empty())
    }

    /// Every moving picture its preview plays: [`Self::moving_picture`],
    /// or an effect's layers.
    pub fn moving_pictures(&self) -> Vec<String> {
        let mut urls: Vec<String> = self.moving_picture().into_iter().collect();
        if let Some(effect) = self.effect() {
            urls.extend(effect.layers.iter().map(|layer| layer.src.clone()));
        }
        urls
    }
}

/// The moving version of a decoration's or nameplate's still: Discord's
/// media path serves `/collectibles-shop/{sku}/animated` beside
/// `/static`, and a decoration preset flattened by `passthrough=false`
/// moves with `passthrough=true`.
pub fn moving_collectible(still: &str) -> Option<String> {
    if still.contains("/collectibles-shop/") {
        return still
            .strip_suffix("/static")
            .map(|base| format!("{base}/animated"));
    }
    still
        .contains("passthrough=false")
        .then(|| still.replace("passthrough=false", "passthrough=true"))
}

/// A category of the shop, with the products it sells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopCategory {
    pub sku: String,
    pub name: String,
    pub summary: String,
    /// Sold only for Orbs.
    pub orbs_only: bool,
    pub ends: Option<u64>,
    /// Its banner's still, drawn behind its name.
    pub banner: Option<String>,
    pub products: Vec<ShopProduct>,
}

/// A saved payment method, as Discord names it: never a card's number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentMethod {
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

/// The shop as its pages open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShopCatalog {
    pub categories: Vec<ShopCategory>,
    /// The SKUs this account owns: products, what bundles give, and items.
    pub owned: HashSet<String>,
    pub orbs: Option<u64>,
    pub sources: Vec<PaymentMethod>,
}

impl ShopCatalog {
    /// A product by its SKU, with its category's name.
    pub fn product(&self, sku: &str) -> Option<(&ShopCategory, &ShopProduct)> {
        self.categories.iter().find_map(|category| {
            category
                .products
                .iter()
                .find(|product| product.sku == sku)
                .map(|product| (category, product))
        })
    }

    /// The products of `product`'s group in its category, itself among them,
    /// in Discord's order; none for one sold alone.
    pub fn variants(&self, product: &ShopProduct) -> Vec<&ShopProduct> {
        let Some(variant) = &product.variant else {
            return Vec::new();
        };
        // Every card in view asks, on every view: a product of this catalog
        // is found by where it lies in its category's, not by comparing its
        // SKU with the hundreds before it.
        let place = std::ptr::from_ref(product);
        let Some(category) = self
            .categories
            .iter()
            .find(|category| category.products.as_ptr_range().contains(&place))
            .or_else(|| self.product(&product.sku).map(|(category, _)| category))
        else {
            return Vec::new();
        };
        category
            .products
            .iter()
            .filter(|other| {
                other
                    .variant
                    .as_ref()
                    .is_some_and(|other| other.base == variant.base)
            })
            .collect()
    }

    /// Whether this account owns a product: it, or all it gives.
    pub fn owns(&self, product: &ShopProduct) -> bool {
        self.owned.contains(&product.sku)
            || (!product.items.is_empty()
                && product
                    .items
                    .iter()
                    .all(|item| self.owned.contains(&item.sku)))
    }

    /// Every product's preview picture, each once, in Discord's order: what
    /// goes to the disk cache ahead, so a filter or a search shows its
    /// cards' pictures at once.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        let mut seen = HashSet::new();
        self.categories
            .iter()
            .flat_map(|category| &category.products)
            .filter_map(ShopProduct::preview_picture)
            .filter(move |url| seen.insert(*url))
    }
}

/// What Discord would charge for a purchase, taxes and all, in a
/// currency's smallest unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopInvoice {
    pub subtotal: i64,
    pub tax: i64,
    pub total: i64,
    pub currency: String,
    /// The taxes are part of the subtotal.
    pub tax_inclusive: bool,
}

/// How a purchase or a claim with Orbs went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShopOutcome {
    /// Discord took it; a gift's code, for its link.
    Done { gift_code: Option<String> },
    /// The bank asks to confirm the payment, which Discord's own page does:
    /// where Discord said to go, if it did.
    Authenticate { url: Option<String> },
    /// Discord refused, with its reason: nothing was charged.
    Refused(String),
    /// It never went, or was held back before Discord looked at it: a try
    /// before it with the same id may still have gone through.
    Unsent(String),
    /// No answer came: whether Discord took it is unknown.
    Unsure(String),
}

/// What the Shop asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShopAsk {
    /// The catalog, what's owned, the Orbs and the payment methods.
    Load,
    /// What's owned, the Orbs and the payment methods, without the catalog,
    /// which was just read ahead.
    Account,
    /// The catalog alone, read ahead in the background a little after the
    /// start: as kept on disk ([`ShopAnswer::Kept`]), then from Discord
    /// unless what's kept is recent ([`ShopAnswer::Ahead`]); nothing comes
    /// when neither can be had.
    Precache,
    /// What buying `sku` through `source` would charge, as the checkout
    /// `load_id`.
    Preview {
        sku: String,
        source: String,
        currency: Option<String>,
        gift: bool,
        load_id: String,
    },
    /// Whether `recipient` may be given `sku`.
    GiftCheck { recipient: String, sku: String },
    /// A purchase, sent once.
    Buy(Box<ShopPurchase>),
    /// Claim `sku` with Orbs, as the checkout `checkout_id`; sent once.
    Redeem { sku: String, checkout_id: String },
}

/// A purchase of `sku` through `source` for the `amount` in `currency` the
/// preview said, for `gift_to` if any, as the checkout `load_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShopPurchase {
    pub sku: String,
    pub source: String,
    pub amount: i64,
    pub currency: String,
    pub gift_to: Option<String>,
    pub load_id: String,
}

/// What Discord answered a [`ShopAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShopAnswer {
    Loaded(Result<ShopCatalog, String>),
    /// The catalog kept on disk: its categories, without what's owned, the
    /// Orbs or the payment methods.
    Kept(ShopCatalog),
    /// As [`Self::Kept`], but as Discord just gave it to this login
    /// ([`ShopAsk::Precache`]).
    Ahead(ShopCatalog),
    /// What [`ShopAsk::Account`] found, with no categories.
    Account(Result<ShopCatalog, String>),
    Previewed {
        load_id: String,
        source: String,
        result: Result<ShopInvoice, String>,
    },
    GiftChecked {
        recipient: String,
        sku: String,
        result: Result<bool, String>,
    },
    Bought {
        load_id: String,
        outcome: ShopOutcome,
    },
    Redeemed {
        checkout_id: String,
        outcome: ShopOutcome,
    },
    /// Discord asked for a captcha first: its page, to open.
    Captcha(String),
}
