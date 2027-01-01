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
/// How many of the products after those in view, in the Shop's order, have
/// their stills fetched to the disk cache while it shows, behind every
/// picture shown: about two screens of cards. The whole catalog's were some
/// 250 MB, most never looked at.
pub const PRECACHED_STILLS: usize = 48;
/// How many of those have the pictures their previews play fetched too, after
/// the stills: about a screen, so those scrolled to play at once, without
/// waiting for the network.
pub const PRECACHED_MOVING: usize = 24;

/// Whether `text` has `word`, a lowercase one, in it, whatever `text`'s
/// case. The window asks it of every product after each message while the
/// Shop is searched, so plain ASCII is compared where it is, not copied.
fn says(text: &str, word: &str) -> bool {
    if !text.is_ascii() {
        return text.to_lowercase().contains(word);
    }
    word.is_empty()
        || text
            .as_bytes()
            .windows(word.len())
            .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
}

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

/// Why a purchase opened again isn't a new one.
pub(super) const UNANSWERED: &str = "An earlier try of this purchase may still have gone through.";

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
    /// A try with this id may have gone through: Discord gave no final
    /// answer for it. The id stays until one comes.
    pub unanswered: bool,
    /// What Discord would charge, from its preview.
    pub invoice: Loaded<ShopInvoice>,
    pub stage: CheckoutStage,
}

impl Checkout {
    /// Whether it's to be kept as it's left: it may have gone through, and
    /// Discord gave no final answer yet.
    fn to_keep(&self) -> bool {
        self.unanswered && !matches!(self.stage, CheckoutStage::Done { .. })
    }

    /// One kept, opened again. The bank's step may have been left undone:
    /// it can be bought again, as the same purchase.
    fn reopened(mut self) -> Self {
        if matches!(self.stage, CheckoutStage::Authenticate { .. }) {
            self.stage = CheckoutStage::Failed {
                why: UNANSWERED.into(),
                unsure: true,
            };
        }
        self
    }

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
    /// When the catalog shown was read ahead from Discord by this login
    /// ([`ShopAnswer::Ahead`]), in Unix milliseconds; 0 for one kept on
    /// disk, which may be another login's, or older.
    pub(super) ahead_at: u64,
    pub search: String,
    pub filter: ShopFilter,
    pub sort: ShopSort,
    /// The one chosen by its swatch of each group of variants, by the
    /// group's SKU: which its card shows.
    pub variants: HashMap<String, String>,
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
    /// The products whose cards are in view, by SKU, whose previews play.
    pub in_view: Vec<String>,
    /// The previews' stills of the cards in view, and of those a screen
    /// away, kept while they are.
    near: Vec<String>,
    away: Vec<String>,
    /// The list of cards moves ([`ShopInput::InView`]).
    moves: bool,
    /// The stills among those that were long in coming
    /// ([`ShopInput::Late`]), each with what shows in its place until it
    /// does ([`ShopProduct::stand_ins`]); none once the Shop closes.
    late: HashMap<String, Vec<String>>,
    /// The moving pictures of the previews playing (the cards' in view, the
    /// details' and the checkout's), kept while they play.
    playing: Vec<String>,
    /// The pictures a wishlist's tiles in view and near show
    /// ([`ShopInput::Wished`]), kept while they do, the Shop closed or not.
    wished: Vec<String>,
    /// The product [`ShopInput::Open`] waits for the catalog to show.
    wanted: Option<String>,
    /// The product it waited for isn't in the catalog, which its screen
    /// says until something else is done there.
    pub not_sold: bool,
    /// The checkouts closed before Discord gave a final answer: opened
    /// again each is the same one, which Discord charges once.
    unsure: Vec<Checkout>,
    /// The pictures sent to the disk cache ahead this session.
    sent_ahead: std::collections::HashSet<String>,
    /// Where each product is in the catalog ([`Shop::product`]), and a count
    /// of the catalogs shown, which says when what was made of one is old.
    places: HashMap<String, (usize, usize)>,
    pub catalogs: u64,
}

/// A run of products the Shop shows under a heading: a category's, or with
/// none the products sorted together.
#[derive(Debug)]
pub struct ShopSection<'a> {
    pub category: Option<&'a ShopCategory>,
    pub products: Vec<&'a ShopProduct>,
}

impl Shop {
    /// A product by its SKU. Each card in view asks after every message: it's
    /// looked up, as comparing a large catalog's SKUs one by one for each was
    /// most of what the Shop cost at rest.
    pub fn product(&self, sku: &str) -> Option<&ShopProduct> {
        let catalog = self.catalog.value.as_ref()?;
        self.places
            .get(sku)
            .and_then(|(category, product)| {
                catalog.categories.get(*category)?.products.get(*product)
            })
            .filter(|product| product.sku == sku)
            .or_else(|| catalog.product(sku).map(|(_, product)| product))
    }

    /// Another catalog shows: where its products are, for [`Self::product`].
    fn index(&mut self) {
        self.catalogs += 1;
        self.places.clear();
        let Some(catalog) = &self.catalog.value else {
            return;
        };
        for (at, category) in catalog.categories.iter().enumerate() {
            for (place, product) in category.products.iter().enumerate() {
                self.places
                    .entry(product.sku.clone())
                    .or_insert((at, place));
            }
        }
    }

    /// The pictures the Shop shows while `shown`, which stay meanwhile: the
    /// stills of the cards in view, then what plays, then the stills a screen
    /// away, each late one with what stands in for it; and, shown or not, a
    /// wishlist's. They're asked for in this order. A catalog's all at once
    /// would be hundreds of large pictures, those in view waiting behind the
    /// rest.
    pub fn pictures(&self, shown: bool) -> impl Iterator<Item = &str> {
        self.with_late(&self.near)
            .chain(&self.playing)
            .chain(self.with_late(&self.away))
            .filter(move |_| shown)
            .chain(&self.wished)
            .map(String::as_str)
    }

    /// `urls`, each late one followed by what stands in for it.
    fn with_late<'a>(&'a self, urls: &'a [String]) -> impl Iterator<Item = &'a String> {
        urls.iter().flat_map(move |url| {
            std::iter::once(url).chain(self.late.get(url).into_iter().flatten())
        })
    }

    /// Whether `cards`, `near`, `away` and `rests` are what [`ShopInput::InView`]
    /// said last.
    pub fn shows(&self, cards: &[&str], near: &[&str], away: &[&str], rests: bool) -> bool {
        self.in_view == cards && self.near == near && self.away == away && self.moves != rests
    }

    /// The stills of the cards in view and a screen away, and their
    /// categories' banners.
    pub fn stills(&self) -> impl Iterator<Item = &String> {
        self.near.iter().chain(&self.away)
    }

    /// Whether the still at `url` was long in coming, so a card shows
    /// another of its product's pictures until it does.
    pub fn is_late(&self, url: &str) -> bool {
        self.late.contains_key(url)
    }

    /// Every picture its cards may have shown: what goes as it closes.
    pub(super) fn every_picture(&self) -> impl Iterator<Item = String> {
        self.catalog
            .value
            .iter()
            .flat_map(|catalog| &catalog.categories)
            .flat_map(|category| {
                let products = category.products.iter().flat_map(|product| {
                    product
                        .preview_picture()
                        .map(str::to_owned)
                        .into_iter()
                        .chain(product.moving_pictures())
                });
                category.banner.clone().into_iter().chain(products)
            })
            .chain(self.late.values().flatten().cloned())
    }

    /// The Shop closed: opened again, its stills are waited for afresh.
    pub(super) fn forget_late(&mut self) {
        self.late.clear();
    }

    /// `products` with one of each group of variants, where its first was:
    /// the one chosen by its swatch when it's among them, else that first.
    fn one_of_each<'a>(&self, products: Vec<&'a ShopProduct>) -> Vec<&'a ShopProduct> {
        let mut places: HashMap<&str, usize> = HashMap::new();
        let mut kept: Vec<&ShopProduct> = Vec::with_capacity(products.len());
        for product in products {
            let Some(variant) = &product.variant else {
                kept.push(product);
                continue;
            };
            if let Some(place) = places.get(variant.base.as_str()) {
                if self.variants.get(&variant.base) == Some(&product.sku) {
                    kept[*place] = product;
                }
            } else {
                places.insert(&variant.base, kept.len());
                kept.push(product);
            }
        }
        kept
    }

    /// The products whose previews play: the details' or the checkout's,
    /// and those of the cards in view.
    fn playing_products(&self) -> impl Iterator<Item = &ShopProduct> {
        [
            self.details.as_deref(),
            self.checkout.as_ref().map(|checkout| checkout.sku.as_str()),
        ]
        .into_iter()
        .flatten()
        .chain(self.in_view.iter().map(String::as_str))
        .filter_map(|sku| self.product(sku))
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
                    says(&product.name, word)
                        || says(&category.name, word)
                        || says(&product.summary, word)
                        || product
                            .variant
                            .as_ref()
                            .is_some_and(|variant| says(&variant.label, word))
                })
        };
        if self.sort == ShopSort::Featured {
            return catalog
                .categories
                .iter()
                .map(|category| ShopSection {
                    category: Some(category),
                    products: self.one_of_each(
                        category
                            .products
                            .iter()
                            .filter(|product| found(category, product))
                            .collect(),
                    ),
                })
                .filter(|section| !section.products.is_empty())
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        let products: Vec<&ShopProduct> = catalog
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
        let mut products = self.one_of_each(products);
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
    /// Whether the Shop's screen, with its cards, is the DM list's.
    pub fn shop_screen(&self) -> bool {
        self.navigation == Navigation::DirectMessages && self.dm_screen == Some(DmScreen::Shop)
    }

    /// Whether the Shop shows: its screen in the DM list, or its details
    /// or checkout over the window.
    pub fn shop_shown(&self) -> bool {
        self.shop_screen() || self.shop.details.is_some() || self.shop.checkout.is_some()
    }
}

/// Input of the Shop's screen and its dialogs.
#[derive(Clone, Debug)]
pub enum ShopInput {
    /// Read the catalog, unless one under way or fresh.
    Load,
    /// Which cards are in view changed: the products' SKUs, whose previews
    /// play, and the stills of those and of the cards a screen away.
    InView {
        cards: Vec<String>,
        near: Vec<String>,
        away: Vec<String>,
        /// The list rests: while it moves, what comes next isn't known, and
        /// nothing is fetched ahead.
        rests: bool,
    },
    /// These stills, of cards in view or near, didn't come in the time one
    /// takes: they're asked for once more, and what else shows their
    /// products is asked for too, to show meanwhile.
    Late(Vec<String>),
    /// Open the Shop on a product, by its SKU: its details show as soon as
    /// a catalog has it.
    Open(String),
    /// The pictures a wishlist's tiles show now: those it no longer shows
    /// go. None once no wishlist shows.
    Wished(Vec<String>),
    /// Read it again.
    Reload,
    Search(String),
    Filter(ShopFilter),
    Sort(ShopSort),
    /// Open a product's details, or close them.
    Details(Option<String>),
    /// A swatch: its group's card shows this product, by its SKU, and so do
    /// the open details of one of that group. It buys nothing.
    Variant(String),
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
        let scrolled = matches!(input, ShopInput::InView { .. });
        let was: Vec<String> = if scrolled {
            let shop = &self.state.shop;
            shop.pictures(true).map(str::to_owned).collect()
        } else {
            Vec::new()
        };
        let mut effects = self.shop_input_now(input);
        effects.extend(self.shop_moved());
        effects.extend(self.call_off_scrolled_past(was));
        effects
    }

    /// Calls off the downloads of those of `was`, the Shop's pictures before
    /// a scroll, whose cards it left behind before they came: a catalog
    /// scrolled through had over a thousand on their way, each downloaded and
    /// decoded whole for nobody, while those in view waited.
    fn call_off_scrolled_past(&mut self, mut was: Vec<String>) -> Vec<Effect> {
        was.retain(|url| {
            self.requested_pictures.contains(url) && !self.state.pictures.contains_key(url)
        });
        if was.is_empty() {
            return vec![];
        }
        let shown: std::collections::HashSet<&str> = self.state.shop.pictures(true).collect();
        was.retain(|url| !shown.contains(url.as_str()));
        self.let_go_or_call_off(was)
    }

    /// What the Shop plays may have changed: the moving pictures of the
    /// previews playing are kept while they play; and the stills of the
    /// cards after those in view, then what the first of them play, go to
    /// the disk cache ahead, each once a session, so what's scrolled to
    /// shows and plays at once. Nothing while the Shop doesn't show, in the
    /// preview, nor in a call, which with what's streamed in it needs the
    /// line more.
    pub(super) fn shop_moved(&mut self) -> Vec<Effect> {
        self.show_wanted();
        let shown = self.state.shop_shown();
        let nitro = self.discord_nitro();
        let shop = &self.state.shop;
        let playing: Vec<String> = shop
            .playing_products()
            .flat_map(ShopProduct::moving_pictures)
            .collect();
        let ahead: Vec<String> =
            if shown && !self.state.preview && !self.line_is_busy() && !shop.moves {
                let sections = shop.sections(nitro);
                let products = || sections.iter().flat_map(|section| section.products.iter());
                // From the first card in view on, or from the Shop's top.
                let first = shop
                    .in_view
                    .first()
                    .and_then(|sku| products().position(|product| product.sku == *sku))
                    .unwrap_or(0);
                let mut seen = std::collections::HashSet::new();
                let next = |more: usize| products().skip(first).take(shop.in_view.len() + more);
                next(PRECACHED_STILLS)
                    .filter_map(|product| product.preview_picture().map(str::to_owned))
                    .chain(next(PRECACHED_MOVING).flat_map(|product| product.moving_pictures()))
                    .filter(|url| !shop.sent_ahead.contains(url) && seen.insert(url.clone()))
                    .collect()
            } else {
                Vec::new()
            };
        let shop = &mut self.state.shop;
        shop.playing = playing;
        if ahead.is_empty() {
            return vec![];
        }
        shop.sent_ahead.extend(ahead.iter().cloned());
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::PrefetchPictures(ahead),
        ))]
    }

    /// Whether a call is on, or a stream watched in it.
    fn line_is_busy(&self) -> bool {
        self.state.voice.room.is_some()
    }

    /// The product [`ShopInput::Open`] waits for shows its details once the
    /// catalog has it. One the whole catalog lacks isn't sold now, and none
    /// is waited for once the Shop's screen closed.
    fn show_wanted(&mut self) {
        let on_screen = self.state.shop_screen();
        let shop = &mut self.state.shop;
        let Some(sku) = shop.wanted.take_if(|_| on_screen) else {
            shop.wanted = None;
            return;
        };
        let found = shop
            .catalog
            .value
            .as_ref()
            .map(|catalog| catalog.product(&sku).is_some());
        match found {
            Some(true) if shop.checkout.is_none() => {
                shop.details = Some(sku);
                shop.use_error = None;
                shop.used = false;
            }
            Some(true) => {}
            Some(false) if !shop.catalog.loading => {
                shop.not_sold = shop.catalog.error.is_none();
            }
            // The catalog that comes may have it.
            _ => shop.wanted = Some(sku),
        }
    }

    fn shop_input_now(&mut self, input: ShopInput) -> Vec<Effect> {
        if !matches!(
            input,
            ShopInput::InView { .. } | ShopInput::Late(_) | ShopInput::Wished(_)
        ) {
            self.state.shop.not_sold = false;
        }
        match input {
            ShopInput::Open(sku) => {
                let home = Action::Navigate(Navigation::DirectMessages);
                let mut effects = self.dispatch(home);
                effects.extend(self.dispatch(Action::OpenDmScreen(DmScreen::Shop)));
                // Already open, its catalog may be old or have failed.
                effects.extend(self.shop_input_now(ShopInput::Load));
                self.state.shop.wanted = Some(sku);
                effects
            }
            ShopInput::Wished(urls) => {
                let was = std::mem::replace(&mut self.state.shop.wished, urls);
                let wished = &self.state.shop.wished;
                let gone: Vec<String> = was
                    .into_iter()
                    .filter(|url| !wished.contains(url))
                    .collect();
                self.let_go_unless_shown(gone);
                vec![]
            }
            ShopInput::InView {
                cards,
                near,
                away,
                rests,
            } => {
                self.state.shop.moves = !rests;
                self.state.shop.in_view = cards;
                self.state.shop.near = near;
                self.state.shop.away = away;
                vec![]
            }
            ShopInput::Late(urls) => {
                let pictures = &self.state.pictures;
                let shop = &mut self.state.shop;
                let late: Vec<String> = urls
                    .into_iter()
                    .filter(|url| !pictures.contains_key(url))
                    .filter(|url| shop.stills().any(|still| still == url))
                    .collect();
                if late.is_empty() {
                    return vec![];
                }
                tracing::info!(
                    pictures = late.len(),
                    "the Shop's pictures are late: asking for them again"
                );
                for url in &late {
                    let stand_ins: Vec<String> = shop
                        .catalog
                        .value
                        .iter()
                        .flat_map(|catalog| &catalog.categories)
                        .flat_map(|category| &category.products)
                        .find(|product| product.preview_picture() == Some(url.as_str()))
                        .map(|product| product.stand_ins().map(str::to_owned).collect())
                        .unwrap_or_default();
                    shop.late.insert(url.clone(), stand_ins);
                }
                // One still on its way moves ahead; one lost goes again.
                self.load_pictures_first(late)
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
                    self.state.shop.index();
                    return vec![];
                }
                let shop = &mut self.state.shop;
                if !shop.catalog.start() {
                    return vec![];
                }
                // Read ahead a moment ago, the catalog isn't asked for
                // again: only what's this account's.
                let ahead = matches!(input, ShopInput::Load)
                    && shop.catalog.value.is_some()
                    && crate::clock::now_ms().saturating_sub(shop.ahead_at) < FRESH_MS;
                ask(if ahead {
                    ShopAsk::Account
                } else {
                    ShopAsk::Load
                })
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
            ShopInput::Variant(sku) => {
                let shop = &mut self.state.shop;
                let group = |sku: &str| {
                    let (_, product) = shop.catalog.value.as_ref()?.product(sku)?;
                    Some(product.variant.as_ref()?.base.clone())
                };
                let Some(base) = group(&sku) else {
                    return vec![];
                };
                let open = shop.details.as_deref().and_then(group);
                if shop.checkout.is_none() && open.as_ref() == Some(&base) {
                    shop.details = Some(sku.clone());
                    shop.use_error = None;
                    shop.used = false;
                }
                shop.variants.insert(base, sku);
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
                let shop = &mut self.state.shop;
                let Some(checkout) = shop
                    .checkout
                    .as_mut()
                    .filter(|checkout| checkout.gift && checkout.stage != CheckoutStage::Sending)
                else {
                    return vec![];
                };
                // Each friend's gift is a purchase of its own: with the id
                // of another's that may have gone through, Discord would
                // answer for that one and send this friend nothing.
                let mut moved = false;
                if checkout.gift_to.as_ref() != Some(&friend) {
                    let kept = shop
                        .unsure
                        .iter()
                        .position(|kept| {
                            kept.gift
                                && kept.sku == checkout.sku
                                && kept.gift_to.as_ref() == Some(&friend)
                        })
                        .map(|at| shop.unsure.remove(at).reopened());
                    let next = kept.or_else(|| {
                        checkout.unanswered.then(|| Checkout {
                            load_id: checkout_id(),
                            unanswered: false,
                            stage: CheckoutStage::Review,
                            ..checkout.clone()
                        })
                    });
                    if let Some(next) = next {
                        let left = std::mem::replace(checkout, next);
                        shop.unsure.extend(Some(left).filter(Checkout::to_keep));
                        moved = true;
                    }
                }
                checkout.gift_to = Some(friend.clone());
                checkout.gift_valid = None;
                if self.state.preview {
                    checkout.gift_valid = Some(Ok(true));
                    return vec![];
                }
                let mut effects = ask(ShopAsk::GiftCheck {
                    recipient: friend,
                    sku: checkout.sku.clone(),
                });
                if moved {
                    effects.extend(self.preview_checkout());
                }
                effects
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
                    let kept = shop.checkout.take().filter(Checkout::to_keep);
                    shop.unsure.extend(kept);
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
        let nitro = self.discord_nitro();
        let shop = &mut self.state.shop;
        let Some(catalog) = shop.catalog.value.as_ref() else {
            return vec![];
        };
        let Some((_, product)) = catalog.product(&sku) else {
            return vec![];
        };
        // Orbs pay for this account's own items only, at Nitro's own price
        // where there's one, as the details' button says.
        let orbs = product.tier(nitro).orbs.or(product.standard.orbs);
        if shop.checkout.is_some() || (pay == ShopPay::Orbs && (gift || orbs.is_none())) {
            return vec![];
        }
        let source = catalog
            .sources
            .iter()
            .find(|method| !method.invalid)
            .map(|method| method.id.clone());
        shop.details = None;
        if let Some(at) = shop
            .unsure
            .iter()
            .position(|kept| kept.sku == sku && kept.pay == pay && kept.gift == gift)
        {
            shop.checkout = Some(shop.unsure.remove(at).reopened());
            return match pay {
                ShopPay::Money => self.preview_checkout(),
                ShopPay::Orbs => vec![],
            };
        }
        shop.checkout = Some(Checkout {
            sku,
            pay,
            source,
            gift,
            gift_to: None,
            gift_valid: None,
            load_id: checkout_id(),
            unanswered: false,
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
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn precache_shop(&mut self) -> Vec<Effect> {
        let shop = &mut self.state.shop;
        // With Data Saver it waits: asked again once that's off.
        if self.state.preview
            || crate::data_saver::on()
            || shop.precached
            || shop.catalog.value.is_some()
            || shop.catalog.loading
        {
            return vec![];
        }
        shop.precached = true;
        ask(ShopAsk::Precache)
    }

    /// The catalog kept on disk came, or the one read ahead, just now from
    /// Discord when `ahead`: it shows until the Shop's own read does, and
    /// replaces none that came from that. While the Shop isn't
    /// shown, the first of its pictures are fetched to the disk cache, not
    /// into memory, so its first screen shows at once when it opens.
    fn shop_kept(&mut self, catalog: ShopCatalog, ahead: bool) -> Vec<Effect> {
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
        shop.index();
        shop.ahead_at = if ahead { crate::clock::now_ms() } else { 0 };
        if self.state.shop_shown() || urls.is_empty() || self.line_is_busy() {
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
                let mut effects = self.shop_kept(catalog, false);
                effects.extend(self.shop_moved());
                effects
            }
            ShopAnswer::Ahead(catalog) => {
                let mut effects = self.shop_kept(catalog, true);
                effects.extend(self.shop_moved());
                effects
            }
            ShopAnswer::Account(result) => {
                let shop = &mut self.state.shop;
                match result {
                    Ok(account) => {
                        shop.catalog.loading = false;
                        shop.catalog.error = None;
                        if let Some(catalog) = &mut shop.catalog.value {
                            catalog.owned = account.owned;
                            catalog.orbs = account.orbs;
                            catalog.sources = account.sources;
                            // As old as its catalog, which is asked for again
                            // once that's no longer fresh.
                            shop.loaded_at = shop.ahead_at;
                        }
                    }
                    Err(why) => shop.catalog.finish(Err(why)),
                }
                self.shop_moved()
            }
            ShopAnswer::Loaded(result) => {
                let ok = result.is_ok();
                let shop = &mut self.state.shop;
                shop.catalog.finish(result);
                shop.index();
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
                checkout.unanswered = true;
                vec![Effect::OpenPage(page)]
            }
            ShopOutcome::Refused(why) => {
                checkout.stage = CheckoutStage::Failed { why, unsure: false };
                // Discord's own answer for this id, and it didn't take it: a
                // next Buy is a new purchase, at the price it says now.
                checkout.load_id = checkout_id();
                checkout.unanswered = false;
                match checkout.pay {
                    ShopPay::Money => self.preview_checkout(),
                    ShopPay::Orbs => vec![],
                }
            }
            ShopOutcome::Unsent(why) => {
                // This try charged nothing, but it says nothing of one
                // before it: the id stays.
                let unsure = checkout.unanswered;
                checkout.stage = CheckoutStage::Failed { why, unsure };
                vec![]
            }
            ShopOutcome::Unsure(why) => {
                // The same id goes with a next Buy, so Discord charges once.
                checkout.stage = CheckoutStage::Failed { why, unsure: true };
                checkout.unanswered = true;
                vec![]
            }
        }
    }
}

/// The preview's wishlist: what its Shop sells.
pub(super) fn preview_wishlist() -> Vec<crate::chat::WishlistItem> {
    let ShopCatalog {
        categories, owned, ..
    } = preview_catalog();
    categories
        .into_iter()
        .flat_map(|category| category.products)
        .map(|product| crate::chat::WishlistItem {
            owned: owned.contains(&product.sku),
            product,
        })
        .collect()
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
                variant: None,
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
                banner: None,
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
                banner: None,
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
