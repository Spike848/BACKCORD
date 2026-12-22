//! Discord's Shop, a screen of the DM list as in Discord's desktop client:
//! the catalog by category, searched, filtered and sorted; a product's
//! details; and its checkout, which buys it with a saved payment method or
//! claims it with Orbs, for this account or as a gift to a friend. A
//! purchase goes only from the checkout's Buy, once per click, at the total
//! Discord's preview said, taxes and all; Discord asking the bank to
//! confirm it opens Discord's own page. See docs/discord/shop.md.

use std::hash::{BuildHasher, Hasher};

use super::*;
use crate::chat::{
    CollectibleKind, ShopAnswer, ShopAsk, ShopCatalog, ShopCategory, ShopInvoice, ShopKind,
    ShopOutcome, ShopProduct,
};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";
/// Discord's billing page, where payment methods are added and payments
/// confirmed with the bank.
pub const BILLING_PAGE: &str = "https://discord.com/settings/billing";
/// How long a catalog read when the Shop opened stays fresh.
const FRESH_MS: u64 = 5 * 60_000;
/// How many of the catalog's pictures, in Discord's order (the first
/// screen's first), are fetched to the disk cache ahead of the Shop's
/// opening: about two screens of cards.
pub const PRECACHED_PICTURES: usize = 48;
/// How many of the products shown, in the Shop's order, have the moving
/// pictures their previews play fetched to the disk cache while it shows,
/// behind every picture shown: about the first screen of cards, so one
/// pointed at plays at once, without waiting for the network.
pub const PRECACHED_MOVING: usize = 24;

/// Which products the Shop shows, as its filters choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShopFilter {
    #[default]
    All,
    Decorations,
    Effects,
    Nameplates,
    Frames,
    Bundles,
    /// Those that can be claimed with Orbs.
    Orbs,
}

impl ShopFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Decorations,
        Self::Effects,
        Self::Nameplates,
        Self::Frames,
        Self::Bundles,
        Self::Orbs,
    ];

    fn takes(self, product: &ShopProduct) -> bool {
        match self {
            Self::All => true,
            Self::Decorations => product.kind == ShopKind::Decoration,
            Self::Effects => product.kind == ShopKind::Effect,
            Self::Nameplates => product.kind == ShopKind::Nameplate,
            Self::Frames => product.kind == ShopKind::Frame,
            Self::Bundles => product.kind == ShopKind::Bundle,
            Self::Orbs => product.standard.orbs.is_some(),
        }
    }
}

/// The Shop's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShopSort {
    /// Discord's, by category.
    #[default]
    Featured,
    PriceLow,
    PriceHigh,
}

/// How a checkout pays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopPay {
    Money,
    Orbs,
}

/// Where a checkout is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutStage {
    /// Showing the price, waiting for Buy.
    Review,
    /// Sent; waiting for Discord.
    Sending,
    /// Bought, with a gift's code.
    Done { gift_code: Option<String> },
    /// The bank asks to confirm the payment, on Discord's page.
    Authenticate { url: Option<String> },
    /// It didn't go through; `unsure` when no answer came, so it may have.
    Failed { why: String, unsure: bool },
}

/// A product being bought.
#[derive(Clone, Debug)]
pub struct Checkout {
    pub sku: String,
    pub pay: ShopPay,
    /// The saved payment method chosen.
    pub source: Option<String>,
    /// A gift: the friend chosen, if one is, and whether Discord says they
    /// may have it.
    pub gift: bool,
    pub gift_to: Option<String>,
    pub gift_valid: Option<Result<bool, String>>,
    /// This checkout's id, which Discord tells a purchase sent twice by.
    pub load_id: String,
    /// What Discord would charge, from its preview.
    pub invoice: Loaded<ShopInvoice>,
    pub stage: CheckoutStage,
}

impl Checkout {
    /// Whether Buy may be pressed: everything the person must see is there,
    /// and nothing is under way.
    pub fn ready(&self, shop: &ShopCatalog, nitro: bool) -> bool {
        if !matches!(
            self.stage,
            CheckoutStage::Review | CheckoutStage::Failed { .. }
        ) {
            return false;
        }
        let Some((_, product)) = shop.product(&self.sku) else {
            return false;
        };
        if !self.gift && shop.owns(product) {
            return false;
        }
        if self.gift && !(self.gift_to.is_some() && self.gift_valid == Some(Ok(true))) {
            return false;
        }
        match self.pay {
            ShopPay::Orbs => product
                .tier(nitro)
                .orbs
                .or(product.standard.orbs)
                .is_some_and(|price| shop.orbs.is_some_and(|orbs| orbs >= price)),
            ShopPay::Money => {
                !self.invoice.loading
                    && self.invoice.value.is_some()
                    && self.source.as_deref().is_some_and(|source| {
                        shop.sources
                            .iter()
                            .any(|method| method.id == source && !method.invalid)
                    })
            }
        }
    }
}

/// The Shop, as its screen shows it.
#[derive(Clone, Debug, Default)]
pub struct Shop {
    pub catalog: Loaded<ShopCatalog>,
    /// When the catalog came, in Unix milliseconds.
    pub loaded_at: u64,
    pub search: String,
    pub filter: ShopFilter,
    pub sort: ShopSort,
    /// The product whose details are open, by its SKU.
    pub details: Option<String>,
    pub checkout: Option<Checkout>,
    /// The kind of collectible being put on from the Shop, and why it
    /// wasn't, or that it was.
    pub using: Option<CollectibleKind>,
    pub use_error: Option<String>,
    pub used: bool,
    /// The catalog was asked to be read ahead this session
    /// ([`ShopAsk::Precache`]).
    pub precached: bool,
    /// The product whose card the pointer is on, whose preview plays.
    pub pointed: Option<String>,
    /// The moving pictures of the previews playing (the card pointed at's,
    /// the details' and the checkout's), kept while they play.
    playing: Vec<String>,
    /// The moving pictures sent to the disk cache ahead this session.
    moving_ahead: std::collections::HashSet<String>,
}

/// A run of products the Shop shows under a heading: a category's, or with
/// none the products sorted together.
#[derive(Debug)]
pub struct ShopSection<'a> {
    pub category: Option<&'a ShopCategory>,
    pub products: Vec<&'a ShopProduct>,
}

impl Shop {
    /// The pictures the Shop shows while `shown`: every product's preview,
    /// which stay while it's open; see [`ShopCatalog::pictures`].
    pub fn pictures(&self, shown: bool) -> impl Iterator<Item = &str> {
        self.catalog
            .value
            .iter()
            .filter(move |_| shown)
            .flat_map(ShopCatalog::pictures)
            .chain(
                self.playing
                    .iter()
                    .filter(move |_| shown)
                    .map(String::as_str),
            )
    }

    /// The products whose previews play: the details' or the checkout's,
    /// and the card pointed at.
    fn playing_products(&self) -> impl Iterator<Item = &ShopProduct> {
        let catalog = self.catalog.value.as_ref();
        [
            self.details.as_deref(),
            self.checkout.as_ref().map(|checkout| checkout.sku.as_str()),
            self.pointed.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter_map(move |sku| catalog?.product(sku).map(|(_, product)| product))
    }

    /// The products shown: those the search and the filter take, by
    /// category in Discord's order, or all together by price.
    pub fn sections(&self, nitro: bool) -> Vec<ShopSection<'_>> {
        let Some(catalog) = &self.catalog.value else {
            return Vec::new();
        };
        let words: Vec<String> = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let found = |category: &ShopCategory, product: &ShopProduct| {
            self.filter.takes(product)
                && words.iter().all(|word| {
                    product.name.to_lowercase().contains(word)
                        || category.name.to_lowercase().contains(word)
                        || product.summary.to_lowercase().contains(word)
                })
        };
        if self.sort == ShopSort::Featured {
            return catalog
                .categories
                .iter()
                .map(|category| ShopSection {
                    category: Some(category),
                    products: category
                        .products
                        .iter()
                        .filter(|product| found(category, product))
                        .collect(),
                })
                .filter(|section| !section.products.is_empty())
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        let mut products: Vec<&ShopProduct> = catalog
            .categories
            .iter()
            .flat_map(|category| {
                category
                    .products
                    .iter()
                    .filter(move |product| found(category, product))
            })
            .filter(|product| seen.insert(product.sku.as_str()))
            .collect();
        let price = |product: &&ShopProduct| {
            product
                .tier(nitro)
                .money
                .as_ref()
                .map_or(u64::MAX, |price| price.amount)
        };
        products.sort_by_key(price);
        if self.sort == ShopSort::PriceHigh {
            products.reverse();
            // Those without a price stay last.
            let unpriced = products
                .iter()
                .take_while(|product| price(product) == u64::MAX)
                .count();
            products.rotate_left(unpriced);
        }
        if products.is_empty() {
            return Vec::new();
        }
        vec![ShopSection {
            category: None,
            products,
        }]
    }
}

impl AppState {
    /// Whether the Shop shows: its screen in the DM list, or its details
    /// or checkout over the window.
    pub fn shop_shown(&self) -> bool {
        (self.navigation == Navigation::DirectMessages && self.dm_screen == Some(DmScreen::Shop))
            || self.shop.details.is_some()
            || self.shop.checkout.is_some()
    }
}

/// Input of the Shop's screen and its dialogs.
#[derive(Clone, Debug)]
pub enum ShopInput {
    /// Read the catalog, unless one under way or fresh.
    Load,
    /// The pointer came onto a product's card, by SKU, or left them all:
    /// its preview plays, and its moving pictures stay while it does.
    Point(Option<String>),
    /// Read it again.
    Reload,
    Search(String),
    Filter(ShopFilter),
    Sort(ShopSort),
    /// Open a product's details, or close them.
    Details(Option<String>),
    /// Open the checkout for a product, paying with Orbs or money, for this
    /// account or as a gift.
    Checkout {
        sku: String,
        pay: ShopPay,
        gift: bool,
    },
    /// Pay through this saved method.
    Source(String),
    /// Give it to this friend.
    GiftTo(String),
    /// The checkout's Buy: the one thing that sends a purchase.
    Buy,
    CloseCheckout,
    /// Put on an owned product: one item is worn at once; a bundle opens
    /// the profile editor.
    Use(String),
    /// Open Discord's billing page, to add a payment method.
    AddPaymentMethod,
    /// Open Discord's page to confirm a payment with the bank.
    Authenticate,
}

/// A new checkout's id: a random UUID, version 4, from the process's
/// random hasher keys, as Discord's client makes one.
pub(super) fn checkout_id() -> String {
    let random = || {
        let mut hasher = std::hash::RandomState::new().build_hasher();
        hasher.write_u128(u128::from(crate::clock::now_ms()));
        hasher.finish()
    };
    let bits = (u128::from(random()) << 64) | u128::from(random());
    let bits = (bits & !(0xf << 76) & !(0xc << 60)) | (0x4 << 76) | (0x8 << 60);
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

fn ask(ask: ShopAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Shop(ask)))]
}

/// The kind of collectible a product puts on, when it's one item.
fn kind_of(product: &ShopProduct) -> Option<CollectibleKind> {
    match product.kind {
        ShopKind::Decoration => Some(CollectibleKind::Decoration),
        ShopKind::Effect => Some(CollectibleKind::Effect),
        ShopKind::Nameplate => Some(CollectibleKind::Nameplate),
        ShopKind::Frame => Some(CollectibleKind::Frame),
        ShopKind::Bundle | ShopKind::Other => None,
    }
}

impl Application {
    pub(super) fn shop_input(&mut self, input: ShopInput) -> Vec<Effect> {
        let mut effects = self.shop_input_now(input);
        effects.extend(self.shop_moved());
        effects
    }

    /// What the Shop plays may have changed: the moving pictures of the
    /// previews playing are kept while they play, and those of the first
    /// cards shown go to the disk cache ahead, each once a session, so a
    /// card pointed at plays at once. Nothing while the Shop doesn't show,
    /// nor in the preview.
    pub(super) fn shop_moved(&mut self) -> Vec<Effect> {
        let shown = self.state.shop_shown();
        let nitro = self.discord_nitro();
        let shop = &self.state.shop;
        let playing: Vec<String> = shop
            .playing_products()
            .flat_map(ShopProduct::moving_pictures)
            .collect();
        let ahead: Vec<String> = if shown && !self.state.preview {
            shop.sections(nitro)
                .iter()
                .flat_map(|section| section.products.iter())
                .take(PRECACHED_MOVING)
                .flat_map(|product| product.moving_pictures())
                .filter(|url| !shop.moving_ahead.contains(url))
                .collect()
        } else {
            Vec::new()
        };
        let shop = &mut self.state.shop;
        shop.playing = playing;
        if ahead.is_empty() {
            return vec![];
        }
        shop.moving_ahead.extend(ahead.iter().cloned());
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::PrefetchPictures(ahead),
        ))]
    }

    fn shop_input_now(&mut self, input: ShopInput) -> Vec<Effect> {
        match input {
            ShopInput::Point(sku) => {
                self.state.shop.pointed = sku;
                vec![]
            }
            ShopInput::Load | ShopInput::Reload => {
                let fresh = matches!(input, ShopInput::Load)
                    && self.state.shop.catalog.value.is_some()
                    && crate::clock::now_ms().saturating_sub(self.state.shop.loaded_at) < FRESH_MS;
                if fresh {
                    return vec![];
                }
                if self.state.preview {
                    let catalog = &mut self.state.shop.catalog;
                    catalog.value.get_or_insert_with(preview_catalog);
                    return vec![];
                }
                if !self.state.shop.catalog.start() {
                    return vec![];
                }
                ask(ShopAsk::Load)
            }
            ShopInput::Search(words) => {
                self.state.shop.search = words;
                vec![]
            }
            ShopInput::Filter(filter) => {
                self.state.shop.filter = filter;
                vec![]
            }
            ShopInput::Sort(sort) => {
                self.state.shop.sort = sort;
                vec![]
            }
            ShopInput::Details(sku) => {
                let shop = &mut self.state.shop;
                if shop.checkout.is_none() {
                    shop.details = sku;
                    shop.use_error = None;
                    shop.used = false;
                }
                vec![]
            }
            ShopInput::Checkout { sku, pay, gift } => self.open_checkout(sku, pay, gift),
            ShopInput::Source(source) => {
                let Some(checkout) = self.state.shop.checkout.as_mut() else {
                    return vec![];
                };
                if checkout.stage == CheckoutStage::Sending
                    || checkout.source.as_ref() == Some(&source)
                {
                    return vec![];
                }
                checkout.source = Some(source);
                self.preview_checkout()
            }
            ShopInput::GiftTo(friend) => {
                let Some(checkout) =
                    self.state.shop.checkout.as_mut().filter(|checkout| {
                        checkout.gift && checkout.stage != CheckoutStage::Sending
                    })
                else {
                    return vec![];
                };
                checkout.gift_to = Some(friend.clone());
                checkout.gift_valid = None;
                if self.state.preview {
                    checkout.gift_valid = Some(Ok(true));
                    return vec![];
                }
                ask(ShopAsk::GiftCheck {
                    recipient: friend,
                    sku: checkout.sku.clone(),
                })
            }
            ShopInput::Buy => self.buy(),
            ShopInput::CloseCheckout => {
                let shop = &mut self.state.shop;
                // Not while a purchase is under way: its answer shows here.
                if shop
                    .checkout
                    .as_ref()
                    .is_some_and(|checkout| checkout.stage != CheckoutStage::Sending)
                {
                    shop.checkout = None;
                }
                vec![]
            }
            ShopInput::Use(sku) => self.use_product(&sku),
            ShopInput::AddPaymentMethod => vec![Effect::OpenPage(BILLING_PAGE.to_owned())],
            ShopInput::Authenticate => {
                let url = match self
                    .state
                    .shop
                    .checkout
                    .as_ref()
                    .map(|checkout| &checkout.stage)
                {
                    Some(CheckoutStage::Authenticate { url }) => url.clone(),
                    _ => return vec![],
                };
                vec![Effect::OpenPage(
                    url.unwrap_or_else(|| BILLING_PAGE.to_owned()),
                )]
            }
        }
    }

    fn open_checkout(&mut self, sku: String, pay: ShopPay, gift: bool) -> Vec<Effect> {
        let shop = &mut self.state.shop;
        let Some(catalog) = shop.catalog.value.as_ref() else {
            return vec![];
        };
        let Some((_, product)) = catalog.product(&sku) else {
            return vec![];
        };
        // Orbs pay for this account's own items only.
        if shop.checkout.is_some()
            || (pay == ShopPay::Orbs && (gift || product.standard.orbs.is_none()))
        {
            return vec![];
        }
        let source = catalog
            .sources
            .iter()
            .find(|method| !method.invalid)
            .map(|method| method.id.clone());
        shop.details = None;
        shop.checkout = Some(Checkout {
            sku,
            pay,
            source,
            gift,
            gift_to: None,
            gift_valid: None,
            load_id: checkout_id(),
            invoice: Loaded::default(),
            stage: CheckoutStage::Review,
        });
        match pay {
            ShopPay::Money => self.preview_checkout(),
            ShopPay::Orbs => vec![],
        }
    }

    /// Asks Discord what the checkout's purchase would charge.
    fn preview_checkout(&mut self) -> Vec<Effect> {
        let nitro = self.discord_nitro();
        let preview = self.state.preview;
        let shop = &mut self.state.shop;
        let (Some(catalog), Some(checkout)) = (shop.catalog.value.as_ref(), shop.checkout.as_mut())
        else {
            return vec![];
        };
        let Some(source) = checkout.source.clone() else {
            return vec![];
        };
        let Some((_, product)) = catalog.product(&checkout.sku) else {
            return vec![];
        };
        let price = product.tier(nitro).money_for(Some(&source)).cloned();
        checkout.invoice = Loaded::default();
        if preview {
            checkout.invoice.value = price.map(|price| ShopInvoice {
                subtotal: price.amount as i64,
                tax: 0,
                total: price.amount as i64,
                currency: price.currency,
                tax_inclusive: true,
            });
            return vec![];
        }
        checkout.invoice.start();
        ask(ShopAsk::Preview {
            sku: checkout.sku.clone(),
            source,
            currency: price.map(|price| price.currency),
            gift: checkout.gift,
            load_id: checkout.load_id.clone(),
        })
    }

    /// The Buy of the checkout: one purchase, at the total the person saw.
    fn buy(&mut self) -> Vec<Effect> {
        let nitro = self.discord_nitro();
        let preview = self.state.preview;
        let shop = &mut self.state.shop;
        let (Some(catalog), Some(checkout)) = (shop.catalog.value.as_ref(), shop.checkout.as_mut())
        else {
            return vec![];
        };
        if !checkout.ready(catalog, nitro) {
            return vec![];
        }
        if preview {
            checkout.stage = CheckoutStage::Failed {
                why: PREVIEW.into(),
                unsure: false,
            };
            return vec![];
        }
        let asked = match checkout.pay {
            ShopPay::Orbs => ShopAsk::Redeem {
                sku: checkout.sku.clone(),
                checkout_id: checkout.load_id.clone(),
            },
            ShopPay::Money => {
                let (Some(invoice), Some(source)) =
                    (checkout.invoice.value.as_ref(), checkout.source.clone())
                else {
                    return vec![];
                };
                ShopAsk::Buy(Box::new(crate::chat::ShopPurchase {
                    sku: checkout.sku.clone(),
                    source,
                    amount: invoice.total,
                    currency: invoice.currency.clone(),
                    gift_to: checkout.gift_to.clone().filter(|_| checkout.gift),
                    load_id: checkout.load_id.clone(),
                }))
            }
        };
        checkout.stage = CheckoutStage::Sending;
        ask(asked)
    }

    fn use_product(&mut self, sku: &str) -> Vec<Effect> {
        let shop = &mut self.state.shop;
        let Some((_, product)) = shop.catalog.value.as_ref().and_then(|catalog| {
            catalog
                .product(sku)
                .filter(|(_, product)| catalog.owns(product))
        }) else {
            return vec![];
        };
        let item = product
            .items
            .first()
            .map(|item| (item.kind, item.sku.clone()));
        match (kind_of(product), item) {
            (Some(kind), Some((_, item))) if shop.using.is_none() => {
                shop.using = Some(kind);
                shop.use_error = None;
                shop.used = false;
                if self.state.preview {
                    shop.using = None;
                    shop.use_error = Some(PREVIEW.into());
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(DiscordCommand::Wear {
                    kind,
                    sku: Some(item),
                }))]
            }
            (None, _) => {
                shop.details = None;
                // The checkout it was just bought in too: it would stay over
                // the editor.
                if shop
                    .checkout
                    .as_ref()
                    .is_some_and(|checkout| matches!(checkout.stage, CheckoutStage::Done { .. }))
                {
                    shop.checkout = None;
                }
                self.dispatch(Action::EditProfile)
            }
            _ => vec![],
        }
    }

    /// Reads the Shop's catalog ahead, once a session, a little after
    /// Discord connects (the backend waits), so the Shop opens at once:
    /// not in the preview, nor once the Shop has read it itself.
    pub(super) fn precache_shop(&mut self) -> Vec<Effect> {
        let shop = &mut self.state.shop;
        if self.state.preview
            || shop.precached
            || shop.catalog.value.is_some()
            || shop.catalog.loading
        {
            return vec![];
        }
        shop.precached = true;
        ask(ShopAsk::Precache)
    }

    /// The catalog read ahead came: it shows until the Shop's own read
    /// does, and replaces none that came from that. While the Shop isn't
    /// shown, the first of its pictures are fetched to the disk cache, not
    /// into memory, so its first screen shows at once when it opens.
    fn shop_kept(&mut self, catalog: ShopCatalog) -> Vec<Effect> {
        let shop = &mut self.state.shop;
        if catalog.categories.is_empty() || shop.loaded_at != 0 {
            return vec![];
        }
        let urls: Vec<String> = catalog
            .pictures()
            .take(PRECACHED_PICTURES)
            .map(str::to_owned)
            .collect();
        shop.catalog.value = Some(catalog);
        if self.state.shop_shown() || urls.is_empty() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::PrefetchPictures(urls),
        ))]
    }

    /// A collectible put on from the Shop went on, or didn't.
    pub(super) fn shop_worn(&mut self, kind: CollectibleKind, result: &Result<(), String>) {
        let shop = &mut self.state.shop;
        if shop.using != Some(kind) {
            return;
        }
        shop.using = None;
        shop.used = result.is_ok();
        shop.use_error = result.as_ref().err().cloned();
    }

    pub(super) fn shop_answered(&mut self, answer: ShopAnswer) -> Vec<Effect> {
        match answer {
            ShopAnswer::Kept(catalog) => {
                let mut effects = self.shop_kept(catalog);
                effects.extend(self.shop_moved());
                effects
            }
            ShopAnswer::Loaded(result) => {
                let ok = result.is_ok();
                let shop = &mut self.state.shop;
                shop.catalog.finish(result);
                if ok {
                    shop.loaded_at = crate::clock::now_ms();
                }
                self.shop_moved()
            }
            ShopAnswer::Previewed {
                load_id,
                source,
                result,
            } => {
                if let Some(checkout) = self.state.shop.checkout.as_mut().filter(|checkout| {
                    checkout.load_id == load_id && checkout.source.as_deref() == Some(&source)
                }) {
                    checkout.invoice.finish(result);
                }
                vec![]
            }
            ShopAnswer::GiftChecked {
                recipient,
                sku,
                result,
            } => {
                if let Some(checkout) = self.state.shop.checkout.as_mut().filter(|checkout| {
                    checkout.sku == sku && checkout.gift_to.as_deref() == Some(&recipient)
                }) {
                    checkout.gift_valid = Some(result);
                }
                vec![]
            }
            ShopAnswer::Bought { load_id, outcome }
            | ShopAnswer::Redeemed {
                checkout_id: load_id,
                outcome,
            } => self.checkout_answered(&load_id, outcome),
            ShopAnswer::Captcha(page) => vec![Effect::OpenPage(page)],
        }
    }

    fn checkout_answered(&mut self, load_id: &str, outcome: ShopOutcome) -> Vec<Effect> {
        let Some(checkout) = self.state.shop.checkout.as_mut().filter(|checkout| {
            checkout.load_id == load_id && checkout.stage == CheckoutStage::Sending
        }) else {
            return vec![];
        };
        match outcome {
            ShopOutcome::Done { gift_code } => {
                let gift = checkout.gift;
                checkout.stage = CheckoutStage::Done { gift_code };
                // What's owned and the Orbs changed.
                if !gift || checkout.pay == ShopPay::Orbs {
                    return self.shop_input(ShopInput::Reload);
                }
                vec![]
            }
            ShopOutcome::Authenticate { url } => {
                let page = url.clone().unwrap_or_else(|| BILLING_PAGE.to_owned());
                checkout.stage = CheckoutStage::Authenticate { url };
                vec![Effect::OpenPage(page)]
            }
            ShopOutcome::Refused(why) => {
                checkout.stage = CheckoutStage::Failed { why, unsure: false };
                // Discord didn't take it: a next Buy is a new purchase, at
                // the price it says now.
                checkout.load_id = checkout_id();
                match checkout.pay {
                    ShopPay::Money => self.preview_checkout(),
                    ShopPay::Orbs => vec![],
                }
            }
            ShopOutcome::Unsure(why) => {
                // The same id goes with a next Buy, so Discord charges once.
                checkout.stage = CheckoutStage::Failed { why, unsure: true };
                vec![]
            }
        }
    }
}

/// The preview's Shop: a few products, owned and not, priced in euros and
/// Orbs, and a saved card.
fn preview_catalog() -> ShopCatalog {
    use crate::chat::{Collectible, PaymentMethod, ShopPrice, ShopTier};
    let euros = |amount: u64, orbs: Option<u64>| ShopTier {
        money: Some(ShopPrice {
            amount,
            currency: "eur".into(),
            exponent: 2,
        }),
        orbs,
        by_source: Vec::new(),
    };
    let product =
        |sku: &str, kind: ShopKind, name: &str, item: Option<CollectibleKind>, tier: ShopTier| {
            ShopProduct {
                sku: sku.into(),
                kind,
                name: name.into(),
                summary: format!("{name}, from the preview's shop"),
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
                standard: tier,
                nitro: None,
                nitro_only: false,
                ends: None,
            }
        };
    ShopCatalog {
        categories: vec![
            ShopCategory {
                sku: "1".into(),
                name: "Ghostly".into(),
                summary: "Spooky things".into(),
                orbs_only: false,
                ends: None,
                products: vec![
                    product(
                        "11",
                        ShopKind::Decoration,
                        "Ghost",
                        Some(CollectibleKind::Decoration),
                        euros(599, Some(1200)),
                    ),
                    product(
                        "12",
                        ShopKind::Nameplate,
                        "Bonsai",
                        Some(CollectibleKind::Nameplate),
                        euros(499, None),
                    ),
                    product("13", ShopKind::Bundle, "Haunted", None, euros(899, None)),
                ],
            },
            ShopCategory {
                sku: "2".into(),
                name: "Sparkles".into(),
                summary: "Shiny effects".into(),
                orbs_only: false,
                ends: None,
                products: vec![
                    product(
                        "21",
                        ShopKind::Effect,
                        "Glitter",
                        Some(CollectibleKind::Effect),
                        euros(399, Some(800)),
                    ),
                    product(
                        "22",
                        ShopKind::Decoration,
                        "Wisp",
                        Some(CollectibleKind::Decoration),
                        euros(299, None),
                    ),
                ],
            },
        ],
        owned: ["22".to_owned()].into_iter().collect(),
        orbs: Some(1000),
        sources: vec![PaymentMethod {
            id: "1".into(),
            kind: 1,
            brand: Some("visa".into()),
            last_4: Some("4242".into()),
            email: None,
            invalid: false,
            default: true,
        }],
    }
}
