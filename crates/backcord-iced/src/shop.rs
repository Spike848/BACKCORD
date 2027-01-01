//! Discord's Shop, a screen of the DM list as in Discord's desktop client:
//! a search, filters by kind and Orbs, an order, and the products by
//! category as cards that preview each on this account's own avatar or
//! name, with their price in money and Orbs and whether they're owned. A
//! card opens its details, which buy it, claim it with Orbs, give it to a
//! friend or put it on; buying opens the checkout, which shows the payment
//! method and the price Discord would charge, taxes and all, before its
//! Buy. What it shows is the core's (`AppState::shop`); see
//! docs/discord/shop.md, docs/client/navigation.md and docs/client/dialogs.md.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use backcord_core::{
    application::{
        AppState, Checkout, CheckoutStage, Shop, ShopFilter, ShopInput, ShopPay, ShopSort,
    },
    chat::{
        ORBS, PaymentMethod, ProfileEffect, ShopCatalog, ShopCategory, ShopKind, ShopProduct,
        Wishlist,
    },
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Point, Rectangle, Size, Task,
    widget::{Space, button, column, container, row, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, bar},
    ctx::{Ctx, Cx},
    dialog::dialog,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    media::Shot,
    pictures::{Face, Icon},
    style::{outlined, rounded},
    sync::{MARGIN, Scroll},
    widgets::{Pic, PlateRow, Rows, scroll_view},
};

/// A card's least width, its preview's height, and the details' and the
/// checkout's widths at most; a narrower window (or a larger zoom) makes
/// them narrower, down to [`LEAST`].
const CARD: f32 = 188.0;
const PREVIEW: f32 = 132.0;
/// A card's height: its preview and three lines, each kept to one line, so
/// where every card goes is known without building it.
const CARD_HEIGHT: f32 = 214.0;
/// A category's heading, with and without what Discord says of it.
const HEADING: f32 = 38.0;
const HEADING_SUMMARY: f32 = 60.0;
/// A category's heading over its banner, and the banner's own height in it.
const HEADING_BANNER: f32 = 132.0;
const BANNER: f32 = 120.0;
/// A swatch of a group's variants on its card and in the details, the room
/// between two, and the most a card shows.
const SWATCH: f32 = 14.0;
const LARGE_SWATCH: f32 = 26.0;
const SWATCH_GAP: f32 = 4.0;
const SWATCHES: usize = 4;
/// How far down a card its kind's line is, which its swatches are on.
const KIND_LINE: f32 = 167.0;
/// The room between cards, and round the list.
const GAP: f32 = 12.0;
const PAD: f32 = 16.0;
/// The least time between the views a profile effect's layers ask for.
const TICK: Duration = Duration::from_millis(16);
/// How long a card's still may take to come before it's late, and another
/// of its product's pictures shows: longer than a download takes, so none
/// shows for a moment before the right one.
const LATE: Duration = Duration::from_secs(4);
const DETAILS: f32 = 520.0;
const CHECKOUT: f32 = 480.0;
const LEAST: f32 = 280.0;
/// The square the checkout shows its product in.
const THUMB: f32 = 80.0;
/// The avatar a decoration is shown around, on a card, in the details and
/// in the checkout.
const AVATAR: f32 = 72.0;
const LARGE_AVATAR: f32 = 120.0;
const THUMB_AVATAR: f32 = 52.0;
/// Where a gift's link goes.
const GIFT_LINK: &str = "https://discord.gift/";
/// The least time between the frames of the Shop's moving previews: none,
/// each at its own pace; a gap skipped frames unevenly
/// ([`crate::animated::Players::thrifty`]).
pub const FRAME_GAP: Duration = Duration::ZERO;
/// The width Discord makes a profile effect's layers for, in whose pixels
/// a layer's place is given.
const EFFECT_WIDTH: f32 = 450.0;

#[derive(Clone, Debug)]
pub enum Event {
    Input(ShopInput),
    /// Copy a gift's link.
    Copy(String),
    /// Local Decoration: wear this decoration's SKU here alone, or none.
    WearLocally(Option<String>),
    /// The cards were scrolled.
    Scrolled(iced::widget::scrollable::Viewport),
    /// This account's own wishlist, on its full profile.
    Wishlist,
    /// A layer of a profile effect's preview shows or goes now, by the
    /// generation of the [`EffectClock`] it was asked in.
    EffectTick(u64),
    /// The stills waited for longest may be late ([`late`]).
    Late,
    /// The list may rest by now: what came into sight plays ([`follow`]).
    Rested,
}

impl Event {
    /// Whether it shows other cards, or in another order.
    pub fn reorders(&self) -> bool {
        matches!(
            self,
            Self::Input(ShopInput::Search(_) | ShopInput::Filter(_) | ShopInput::Sort(_))
        )
    }
}

/// When the Shop's profile effect previews began to play: the cards' in
/// view, a wishlist's tiles' in view and the open details' or checkout's,
/// each by its product. As on a
/// profile, a tick falls due only when one of their layers shows or goes,
/// carrying the generation it was asked in, so one asked before a change
/// does nothing; there is none while no effect plays, nor once the Shop
/// doesn't show, whose clocks stop then. The layers' own frames are their
/// pictures' ([`crate::animated::Animated`]).
#[derive(Debug, Default)]
pub struct EffectClock {
    cards: HashMap<String, Instant>,
    tiles: HashMap<String, Instant>,
    dialog: Option<(String, Instant)>,
    generation: u64,
    /// Whether pictures played when a tick was last asked for: none falls
    /// due while they don't, so one is asked for as they do again.
    played: bool,
}

impl EffectClock {
    /// When the preview of the product `sku` in `slot` began to play.
    fn since(&self, sku: &str, slot: Slot) -> Option<Instant> {
        match slot {
            Slot::Card => self.cards.get(sku).copied(),
            Slot::Details | Slot::Checkout => self
                .dialog
                .as_ref()
                .filter(|(playing, _)| playing == sku)
                .map(|(_, since)| *since),
        }
    }

    /// When the effect of the wishlist's item `sku` began to play.
    pub(crate) fn tile_since(&self, sku: &str) -> Option<Instant> {
        self.tiles.get(sku).copied()
    }

    /// Whether an effect's preview is playing.
    #[cfg(test)]
    pub fn running(&self) -> bool {
        !self.cards.is_empty() || !self.tiles.is_empty() || self.dialog.is_some()
    }

    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// The layers of the product `sku`, when it's a profile effect.
fn effect_of<'a>(state: &'a AppState, sku: &str) -> Option<&'a ProfileEffect> {
    state.shop.product(sku)?.effect()
}

/// The layers of the item `sku` on the open profile's wishlist, when it's a
/// profile effect.
fn wished_effect<'a>(state: &'a AppState, sku: &str) -> Option<&'a ProfileEffect> {
    let Wishlist::Loaded(items) = &state.profile.as_ref()?.profile.wishlist else {
        return None;
    };
    items
        .iter()
        .find(|item| item.product.sku == sku)?
        .product
        .effect()
}

/// The product the open checkout, else the open details, shows.
fn dialog_sku(state: &AppState) -> Option<&str> {
    let shop = &state.shop;
    shop.checkout
        .as_ref()
        .map(|checkout| checkout.sku.as_str())
        .or(shop.details.as_deref())
}

/// Cards came into view or left it, or pictures play again: each effect's
/// preview plays from its beginning as its card comes, and stops as it goes.
fn sync_cards(clock: &mut EffectClock, state: &AppState, plays: bool) -> Task<Message> {
    let in_view: Vec<&String> = state
        .shop
        .in_view
        .iter()
        .filter(|sku| effect_of(state, sku).is_some())
        .collect();
    let changed = keep_playing(&mut clock.cards, &in_view);
    retick(clock, state, plays, changed)
}

/// As [`sync_cards`], for the open profile's wishlist: `in_view` are the
/// items its tiles in view play.
pub(crate) fn sync_tiles(
    clock: &mut EffectClock,
    state: &AppState,
    in_view: &[String],
    plays: bool,
) -> Task<Message> {
    if in_view.is_empty() && clock.tiles.is_empty() {
        return Task::none();
    }
    let in_view: Vec<&String> = in_view
        .iter()
        .filter(|sku| wished_effect(state, sku).is_some())
        .collect();
    let changed = keep_playing(&mut clock.tiles, &in_view);
    retick(clock, state, plays, changed)
}

/// Those of `playing` out of view stop and those come into it begin; whether
/// any did.
fn keep_playing(playing: &mut HashMap<String, Instant>, in_view: &[&String]) -> bool {
    let before = playing.len();
    playing.retain(|sku, _| in_view.contains(&sku));
    let mut changed = playing.len() != before;
    for sku in in_view {
        if !playing.contains_key(*sku) {
            playing.insert((*sku).clone(), Instant::now());
            changed = true;
        }
    }
    changed
}

/// Asks for the next tick when what plays `changed`, or pictures play again.
fn retick(clock: &mut EffectClock, state: &AppState, plays: bool, changed: bool) -> Task<Message> {
    let turned = std::mem::replace(&mut clock.played, plays) != plays;
    if !changed && !turned {
        return Task::none();
    }
    clock.generation += 1;
    effect_tick(clock, state, plays, clock.generation)
}

/// Products, and the counts of the catalogs and of the pictures' changes
/// they were looked for at.
type Stills = (u64, u64, Rc<[Place]>);

/// The Shop's list, where it's scrolled to.
#[derive(Debug, Default)]
pub struct Shelf {
    scroll: Option<Scroll>,
    /// The stills of the cards in view and near that haven't come, and since
    /// when each is waited for; not those already said to be late.
    missing: HashMap<String, Instant>,
    /// An [`Event::Late`] is on its way: one at a time, none once every
    /// still came or was said to be late.
    waiting: bool,
    /// The count of the pictures' changes the stills were last gone through
    /// at: nothing came or went while it's the same.
    gone_through: Option<u64>,
    /// When the list last moved, and the cards in sight that don't play yet,
    /// each with when it came into it ([`Shelf::plays`]).
    moved: Option<Instant>,
    arrived: HashMap<String, Instant>,
    /// An [`Event::Rested`] is on its way.
    resting: bool,
    /// The list's lines as last worked out.
    kept: RefCell<Option<Rc<Lines>>>,
    /// The products whose stills are in memory ([`keep_stills`]).
    stills: RefCell<Option<Stills>>,
}

impl Shelf {
    pub fn scrolled(&mut self, scroll: Scroll) {
        self.scroll = Some(scroll);
        self.moved = Some(Instant::now());
    }

    /// The list rests: a test doesn't wait for it to.
    #[cfg(test)]
    pub fn at_rest(&mut self) {
        self.moved = None;
    }

    /// The [`Event::Rested`] asked for came: another is, if the list moved
    /// since.
    pub fn rested(&mut self) {
        self.resting = false;
    }

    fn rests(&self, now: Instant) -> bool {
        self.moved
            .is_none_or(|moved| now.saturating_duration_since(moved) >= RESTS)
    }

    /// Whether the card of `sku`, in sight at `now`, plays its preview: once
    /// the list rests, or it stayed in sight for a while as it moves slowly.
    /// Each card flown past began to, its pictures downloaded and a pass of
    /// them decoded, for a glimpse of a blur.
    fn plays(&mut self, sku: &str, now: Instant) -> bool {
        if self.rests(now) {
            return true;
        }
        let arrived = match self.arrived.get(sku) {
            Some(arrived) => *arrived,
            None => {
                self.arrived.insert(sku.to_owned(), now);
                now
            }
        };
        now.saturating_duration_since(arrived) >= STAYS
    }
}

/// How long the list stays where it is before the cards in sight play, and
/// how long one stays in sight before it plays while the list moves.
const RESTS: Duration = Duration::from_millis(120);
const STAYS: Duration = Duration::from_millis(600);

/// The list of the Shop's cards.
const LIST: &str = "shop-cards";

/// The list goes back to its top: another search, filter or order shows
/// other cards, and under the old place a shorter list would show nothing.
pub fn to_top(shelf: &mut Shelf) -> Task<Message> {
    shelf.scroll = None;
    iced::widget::operation::scroll_to(
        LIST,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

/// Tells the core which cards are in view, whose previews play, and keeps
/// their effects' clocks: after anything that may have moved or changed
/// them (a scroll, a filter, the window's size, the catalog). Nothing while
/// the Shop's screen doesn't show.
pub fn follow(app: &mut App) -> Task<Message> {
    let shop = &app.client.state().shop;
    let shown = app.client.state().shop_screen();
    if !shown && shop.in_view.is_empty() && app.pointed.shop_effect.cards.is_empty() {
        // Closed, it keeps only where it was scrolled to.
        if app.pointed.shop.gone_through.is_some() {
            app.pointed.shop = Shelf {
                scroll: app.pointed.shop.scroll,
                waiting: app.pointed.shop.waiting,
                resting: app.pointed.shop.resting,
                ..Shelf::default()
            };
        }
        return Task::none();
    }
    let now = Instant::now();
    let (lines, window) = {
        let ctx = app.ctx();
        (shown.then(|| lines(ctx)), ctx.look.window.height)
    };
    let mut shelf = std::mem::take(&mut app.pointed.shop);
    let state = app.client.state();
    let mut cards: Vec<&str> = Vec::new();
    let mut near: Vec<&str> = Vec::new();
    let mut away: Vec<&str> = Vec::new();
    let rests = shelf.rests(now);
    if let Some((lines, catalog)) = lines.as_ref().zip(state.shop.catalog.value.as_ref()) {
        let scroll = place(shelf.scroll, window, lines.total);
        let end = scroll.offset + scroll.height;
        for line in lines.between(scroll.offset - scroll.height, end + scroll.height) {
            let in_sight = line.top + line.height > scroll.offset && line.top < end;
            let stills = if in_sight { &mut near } else { &mut away };
            match &line.line {
                &Line::Heading(category) => {
                    stills.extend(catalog.categories[category].banner.as_deref());
                }
                Line::Cards(places) => {
                    for product in places.iter().map(|place| place.of(catalog)) {
                        stills.extend(product.preview_picture());
                        if !in_sight {
                            continue;
                        }
                        let sku = product.sku.as_str();
                        if state.shop.in_view.iter().any(|playing| playing == sku)
                            || shelf.plays(sku, now)
                        {
                            cards.push(sku);
                        }
                    }
                }
            }
        }
    }
    if rests {
        shelf.arrived.clear();
    }
    let moved = (!state.shop.shows(&cards, &near, &away, rests)).then(|| {
        let owned = |list: Vec<&str>| list.into_iter().map(str::to_owned).collect();
        ShopInput::InView {
            cards: owned(cards),
            near: owned(near),
            away: owned(away),
            rests,
        }
    });
    let mut ask = Task::none();
    if !rests && !shelf.resting {
        shelf.resting = true;
        ask = crate::after(RESTS, Message::Shop(Event::Rested));
    }
    app.pointed.shop = shelf;
    if let Some(moved) = moved {
        app.pointed.shop.gone_through = None;
        app.client
            .dispatch(backcord_core::application::Action::Shop(moved));
        // Asked here: this runs last, and a still pointer brings no other
        // message to ask after it.
        ask = Task::batch([ask, app.ask()]);
    }
    let plays = crate::pictures::plays(app);
    Task::batch([
        ask,
        wait_for_stills(&mut app.pointed.shop, app.client.state(), now),
        // The details open by themselves too, as a catalog that has the
        // product they wait for comes (`ShopInput::Open`).
        sync_dialog(&mut app.pointed.shop_effect, app.client.state(), plays),
        sync_cards(&mut app.pointed.shop_effect, app.client.state(), plays),
    ])
}

/// Notes since when each still in view or near is waited for, at `now`, and
/// has [`late`] look at them once the first may be late. A still is late
/// once at most while the Shop is open, so nothing falls due at rest.
fn wait_for_stills(shelf: &mut Shelf, state: &AppState, now: Instant) -> Task<Message> {
    let shop = &state.shop;
    // After every message: nothing came, went or was scrolled to since.
    let same = shelf.gone_through.replace(state.picture_changes) == Some(state.picture_changes);
    if same && (shelf.missing.is_empty() || shelf.waiting) {
        return Task::none();
    }
    let near: HashSet<&String> = if state.shop_screen() {
        shop.stills().collect()
    } else {
        HashSet::new()
    };
    let waited = |url: &String| !state.pictures.contains_key(url) && !shop.is_late(url);
    shelf
        .missing
        .retain(|url, _| waited(url) && near.contains(url));
    for url in near {
        if waited(url) {
            shelf.missing.entry(url.clone()).or_insert(now);
        }
    }
    if shelf.missing.is_empty() || shelf.waiting {
        return Task::none();
    }
    shelf.waiting = true;
    crate::after(LATE, Message::Shop(Event::Late))
}

/// Tells the core which stills are late at `now`: it asks for them again,
/// and for what shows on their cards meanwhile.
pub fn late(app: &mut App, now: Instant) {
    let shelf = &mut app.pointed.shop;
    shelf.waiting = false;
    shelf.gone_through = None;
    let late: Vec<String> = shelf
        .missing
        .iter()
        .filter(|(_, since)| now.saturating_duration_since(**since) >= LATE)
        .map(|(url, _)| url.clone())
        .collect();
    if !late.is_empty() {
        app.client
            .dispatch(backcord_core::application::Action::Shop(ShopInput::Late(
                late,
            )));
    }
}

/// The details or the checkout opened, closed or shows another product: an
/// effect's preview there plays from its beginning, or stops.
pub fn sync_dialog(clock: &mut EffectClock, state: &AppState, plays: bool) -> Task<Message> {
    let open = dialog_sku(state).filter(|sku| effect_of(state, sku).is_some());
    if open == clock.dialog.as_ref().map(|(sku, _)| sku.as_str()) {
        return Task::none();
    }
    clock.dialog = open.map(|sku| (sku.to_owned(), Instant::now()));
    clock.generation += 1;
    effect_tick(clock, state, plays, clock.generation)
}

/// A tick of the generation `generation` fell due: the view takes the
/// layers that show now, and the next time one shows or goes is asked for.
pub fn effect_tick(
    clock: &mut EffectClock,
    state: &AppState,
    plays: bool,
    generation: u64,
) -> Task<Message> {
    match next_tick(clock, state, plays, generation, Instant::now()) {
        Some(wait) => crate::after(wait, Message::Shop(Event::EffectTick(generation))),
        None => Task::none(),
    }
}

/// How long after `now` a layer of a playing preview shows or goes. None
/// for a tick of an older generation, while pictures don't play, when
/// nothing more changes, and once the Shop doesn't show or the cards and
/// dialog playing went: their clocks stop then. At least [`TICK`], so many
/// effects' changes a moment apart cost one view.
pub(crate) fn next_tick(
    clock: &mut EffectClock,
    state: &AppState,
    plays: bool,
    generation: u64,
    now: Instant,
) -> Option<Duration> {
    if generation != clock.generation {
        return None;
    }
    let shown = state.shop_shown();
    if shown {
        clock
            .cards
            .retain(|sku, _| state.shop.in_view.contains(sku));
    } else {
        clock.cards.clear();
    }
    clock
        .tiles
        .retain(|sku, _| wished_effect(state, sku).is_some());
    if !shown || clock.dialog.as_ref().map(|(sku, _)| sku.as_str()) != dialog_sku(state) {
        clock.dialog = None;
    }
    if !plays {
        return None;
    }
    let shop = clock
        .cards
        .iter()
        .chain(clock.dialog.iter().map(|(sku, since)| (sku, since)))
        .map(|(sku, since)| (effect_of(state, sku), since));
    let tiles = clock
        .tiles
        .iter()
        .map(|(sku, since)| (wished_effect(state, sku), since));
    shop.chain(tiles)
        .filter_map(|(effect, since)| {
            let effect = effect?;
            let time = crate::profile::cycle_time(
                effect,
                now.saturating_duration_since(*since).as_millis() as u64,
            );
            crate::profile::next_change(effect, time).map(|at| Duration::from_millis(at - time))
        })
        .min()
        .map(|wait| wait.max(TICK))
}

fn input(input: ShopInput) -> Message {
    Message::Shop(Event::Input(input))
}

pub fn update(event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Input(input) => {
            cx.dispatch(backcord_core::application::Action::Shop(input));
            Task::none()
        }
        Event::Copy(text) => iced::clipboard::write(text),
        // The window keeps where the list is and the effects' clocks, and
        // opens the profile (`app/mod.rs`).
        Event::Scrolled(_)
        | Event::EffectTick(_)
        | Event::Late
        | Event::Rested
        | Event::Wishlist => Task::none(),
        Event::WearLocally(sku) => {
            let prefs = &mut cx.layout.prefs;
            prefs.local_decoration.clone_from(&sku);
            crate::settings::apply_local_decoration(prefs);
            cx.keep("local_decoration", sku);
            Task::none()
        }
    }
}

/// Whether the details or the checkout is open over the window.
pub fn dialog_open(state: &backcord_core::application::AppState) -> bool {
    state.shop.details.is_some() || state.shop.checkout.is_some()
}

/// What Escape does to them: the checkout closes, unless a purchase is
/// under way, else the details.
pub fn escape(cx: &mut Cx<'_>) -> Task<Message> {
    let shop = &cx.client.state().shop;
    let close = if shop.checkout.is_some() {
        ShopInput::CloseCheckout
    } else {
        ShopInput::Details(None)
    };
    cx.dispatch(backcord_core::application::Action::Shop(close));
    Task::none()
}

/// An amount in a currency's smallest unit as Discord's checkout writes it:
/// "€5.99", "$5.99", "5.99 PLN".
pub fn money(amount: i64, currency: &str, exponent: u8) -> String {
    // An exponent past what a number holds shows the price as less than one.
    let unit = 10u64.saturating_pow(u32::from(exponent));
    let sign = if amount < 0 { "-" } else { "" };
    let amount = amount.unsigned_abs();
    let number = if exponent == 0 {
        grouped(amount)
    } else {
        format!(
            "{}.{:0width$}",
            grouped(amount / unit),
            amount % unit,
            width = usize::from(exponent)
        )
    };
    let symbol = match currency {
        "usd" | "cad" | "aud" => Some("$"),
        "eur" => Some("€"),
        "gbp" => Some("£"),
        "jpy" => Some("¥"),
        _ => None,
    };
    match symbol {
        Some(symbol) => format!("{sign}{symbol}{number}"),
        None => format!("{sign}{number} {}", currency.to_uppercase()),
    }
}

/// A count with its thousands apart: "1,200".
pub(crate) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Orbs as Discord writes them: "1,200 Orbs".
pub fn orbs(count: u64) -> String {
    t(format!("{} Orbs", grouped(count)))
}

/// A saved payment method in words, never more than Discord gives: "Visa
/// ending in 4242", "PayPal (alice@example.com)".
pub fn method_words(method: &PaymentMethod) -> String {
    let brand = method.brand.as_deref().map(|brand| {
        let mut words = brand.replace('_', " ");
        if let Some(first) = words.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        words
    });
    match (
        method.kind,
        brand,
        method.last_4.as_deref(),
        method.email.as_deref(),
    ) {
        (_, Some(brand), Some(last), _) => t(format!("{brand} ending in {last}")),
        (2, _, _, Some(email)) => format!("PayPal ({email})"),
        (2, _, _, None) => "PayPal".to_owned(),
        (_, _, Some(last), _) => t(format!("Card ending in {last}")),
        (_, _, _, Some(email)) => email.to_owned(),
        _ => tr("Payment method").to_owned(),
    }
}

/// A product's kind, as the Shop's filters name it.
fn kind_words(kind: ShopKind) -> &'static str {
    tr(match kind {
        ShopKind::Decoration => "Avatar Decoration",
        ShopKind::Effect => "Profile Effect",
        ShopKind::Nameplate => "Nameplate",
        ShopKind::Frame => "Profile Frame",
        ShopKind::Bundle => "Bundle",
        ShopKind::Other => "Shop",
    })
}

fn filter_words(filter: ShopFilter) -> &'static str {
    tr(match filter {
        ShopFilter::All => "Shop All",
        ShopFilter::Decorations => "Avatar Decorations",
        ShopFilter::Effects => "Profile Effects",
        ShopFilter::Nameplates => "Nameplates",
        ShopFilter::Frames => "Profile Frames",
        ShopFilter::Bundles => "Bundles",
        ShopFilter::Orbs => "Orbs",
    })
}

fn sort_words(sort: ShopSort) -> &'static str {
    tr(match sort {
        ShopSort::Featured => "Featured",
        ShopSort::PriceLow => "Price: Low to High",
        ShopSort::PriceHigh => "Price: High to Low",
    })
}

/// The account has Nitro, whose prices it pays.
pub(crate) fn nitro(ctx: Ctx<'_>) -> bool {
    ctx.app.discord_nitro()
}

/// A product's price line: its money price for this account, or Owned.
pub(crate) fn price_words(catalog: &ShopCatalog, product: &ShopProduct, nitro: bool) -> String {
    if catalog.owns(product) {
        return tr("Owned").to_owned();
    }
    let tier = product.tier(nitro);
    let money = tier
        .money
        .as_ref()
        .map(|price| money(price.amount as i64, &price.currency, price.exponent));
    let orbs = tier.orbs.or(product.standard.orbs).map(self::orbs);
    match (money, orbs) {
        (Some(money), Some(orbs)) => t(format!("{money} or {orbs}")),
        (Some(money), None) => money,
        (None, Some(orbs)) => orbs,
        (None, None) => tr("Not available").to_owned(),
    }
}

/// The pictures the Shop shows: the open details' or checkout's product
/// first, then the core's list of what's in view and near
/// (`Shop::pictures`, from [`follow`]).
pub fn pictures(ctx: Ctx<'_>) -> Vec<String> {
    let shop = &ctx.state.shop;
    let mut urls: Vec<String> = ctx.state.account_avatar.iter().cloned().collect();
    let Some(catalog) = shop.catalog.value.as_ref() else {
        return urls;
    };
    let open = shop
        .details
        .as_deref()
        .or(shop.checkout.as_ref().map(|checkout| checkout.sku.as_str()))
        .and_then(|sku| catalog.product(sku));
    if let Some((_, product)) = open {
        urls.extend(product.preview_picture().map(str::to_owned));
        urls.extend(product.moving_pictures());
    }
    urls.extend(shop.pictures(true).map(str::to_owned));
    urls
}

/// Where a product's preview is drawn: on its card, in its details, or in
/// the checkout. Each has a fixed size, whether its picture has come or
/// not, so nothing round it moves as it comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Card,
    Details,
    Checkout,
}

impl Slot {
    /// The square a picture is drawn within, its shape kept.
    fn side(self) -> f32 {
        match self {
            Slot::Card => PREVIEW - 16.0,
            Slot::Details => 200.0,
            Slot::Checkout => THUMB,
        }
    }

    /// The avatar a decoration is drawn round.
    fn avatar(self) -> f32 {
        match self {
            Slot::Card => AVATAR,
            Slot::Details => LARGE_AVATAR,
            Slot::Checkout => THUMB_AVATAR,
        }
    }

    /// The width a nameplate's row takes.
    fn plate(self) -> f32 {
        match self {
            Slot::Card => CARD - 16.0,
            Slot::Details => 320.0,
            Slot::Checkout => THUMB,
        }
    }
}

/// A picture's size within a square of `side`, its shape kept.
fn contained(width: u32, height: u32, side: f32) -> Size {
    let long = width.max(height).max(1) as f32;
    Size::new(
        (width as f32 * side / long).round().max(1.0),
        (height as f32 * side / long).round().max(1.0),
    )
}

/// A product's still at `url` within a square of `side`: its size, and its copy made
/// at the screen's pixels for it, once its picture has come. The copy is
/// made once and kept with the picture ([`Ctx::fit`]).
pub(crate) fn still(
    ctx: Ctx<'_>,
    url: &str,
    side: f32,
) -> Option<(iced::advanced::image::Handle, Size)> {
    let picture = ctx.state.pictures.get(url)?;
    let size = contained(picture.width, picture.height, side);
    let pixels = |side: f32| (side * ctx.scale).round() as u32;
    let handle = ctx.fit(picture, pixels(size.width), pixels(size.height), false)?;
    Some((handle, size))
}

/// Keeps the copies of every card's still that's in memory through this
/// view, those out of view or hidden by a filter too: so a card shows its
/// picture as soon as it's in view, rather than its placeholder until a
/// copy comes. Only large pictures' copies need it; the rest are kept with
/// their pictures anyway.
fn keep_stills(ctx: Ctx<'_>, catalog: &ShopCatalog) {
    let now = (ctx.state.shop.catalogs, ctx.state.picture_changes);
    let mut stills = ctx.pointed.shop.stills.borrow_mut();
    let held = match &*stills {
        Some((catalogs, changes, held)) if (*catalogs, *changes) == now => Rc::clone(held),
        _ => {
            let held: Rc<[Place]> = catalog
                .categories
                .iter()
                .enumerate()
                .flat_map(|(at, category)| {
                    let products = category.products.iter().enumerate();
                    products.map(move |(place, product)| (Place(at, place), product))
                })
                .filter(|(_, product)| {
                    !matches!(product.kind, ShopKind::Decoration | ShopKind::Nameplate)
                        && product
                            .preview_picture()
                            .is_some_and(|url| ctx.state.pictures.contains_key(url))
                })
                .map(|(place, _)| place)
                .collect();
            *stills = Some((now.0, now.1, Rc::clone(&held)));
            held
        }
    };
    for place in held.iter() {
        let product = place.of(catalog);
        let Some(picture) = product
            .preview_picture()
            .and_then(|url| ctx.state.pictures.get(url))
        else {
            continue;
        };
        let size = contained(picture.width, picture.height, Slot::Card.side());
        let pixels = |side: f32| (side * ctx.scale).round() as u32;
        ctx.keep_fitted(picture, pixels(size.width), pixels(size.height), false);
    }
}

/// A product shown on this account: a decoration round its avatar, a
/// nameplate behind its name, anything else its picture; until that comes,
/// the Shop's glyph, in the same room, or once it's late another picture of
/// what the product gives ([`ShopProduct::stand_ins`]). With `play`, its moving version
/// plays over its still, on the cards in view and in the open details, while pictures play at all (`pictures::plays`: not with
/// the window in the background or minimized) and once it has come.
fn preview<'a>(
    ctx: Ctx<'a>,
    product: &'a ShopProduct,
    slot: Slot,
    play: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let name = state.account_name.as_deref().unwrap_or_default();
    let avatar = state.account_avatar.as_deref();
    let side = slot.side();
    let glyph = || -> Element<'a, Message> {
        ctx.look
            .glyph(
                Icon::Shop,
                if slot == Slot::Details { 48 } else { 32 },
                theme.faint,
            )
            .into()
    };
    let instead = |url: &str| -> Element<'a, Message> {
        let other = state
            .shop
            .is_late(url)
            .then(|| product.stand_ins().find_map(|url| still(ctx, url, side)))
            .flatten();
        match other {
            Some((handle, size)) => Pic::new(handle, size).into(),
            None => glyph(),
        }
    };
    let shown: Element<'a, Message> = match (product.kind, product.preview_picture()) {
        (ShopKind::Decoration, Some(decoration)) => ctx.face(Face {
            decoration: Some(decoration),
            round: true,
            play,
            ..Face::new(avatar, name, slot.avatar())
        }),
        (ShopKind::Nameplate, Some(plate)) => {
            let height = if slot == Slot::Checkout { 36.0 } else { 44.0 };
            let face = row![
                ctx.avatar(avatar, name, 32.0, 16.0, 1.0),
                elide(name).size(14).font(SEMIBOLD).color(theme.text),
            ]
            .spacing(8)
            .padding([0, 8])
            .height(height)
            .align_y(Alignment::Center);
            let strip = crate::members::plate_picture(ctx, plate, height, 8.0, 0.6, play);
            container(PlateRow::new(face, strip, None, theme.raised, 0.0, 1.0).account())
                .width(slot.plate())
                .clip(true)
                .into()
        }
        (ShopKind::Effect, Some(url)) => match still(ctx, url, side) {
            Some((handle, size)) => {
                let since = play
                    .then(|| ctx.pointed.shop_effect.since(&product.sku, slot))
                    .flatten();
                effect_preview(ctx, product, handle, size, since)
            }
            None => instead(url),
        },
        (_, Some(url)) => match still(ctx, url, side) {
            Some((handle, size)) => {
                let moving = play
                    .then(|| product.moving_picture())
                    .flatten()
                    .and_then(|moving| {
                        ctx.moving(&moving, size, iced::Rectangle::with_size(size), false)
                    });
                match moving {
                    Some(moving) => moving.forever().still(Some(handle)).into(),
                    None => Pic::new(handle, size).into(),
                }
            }
            None => instead(url),
        },
        (_, None) => glyph(),
    };
    // The room is the slot's whatever shows in it.
    let width = if product.kind == ShopKind::Nameplate {
        slot.plate()
    } else {
        side
    };
    container(shown)
        .center_x(width)
        .center_y(side)
        .clip(true)
        .into()
}

/// A profile effect's preview `size` big, over a profile card's ground:
/// its still at rest, and while it plays (`since` then, while pictures
/// play) its layers instead, each from its start for its duration and again
/// after its delay, as on a profile, each layer's frames its picture's. Its
/// still shows until a layer's picture has come, so it never goes bare.
pub(crate) fn effect_preview<'a>(
    ctx: Ctx<'a>,
    product: &'a ShopProduct,
    still: iced::advanced::image::Handle,
    size: Size,
    since: Option<Instant>,
) -> Element<'a, Message> {
    let ground = ctx.look.theme.wash(0.06);
    let card = || {
        container(Space::new())
            .width(size.width)
            .height(size.height)
            .style(move |_| rounded(ground, 6))
    };
    let pictures = &ctx.state.pictures;
    let playing = since.zip(product.effect()).filter(|(_, effect)| {
        ctx.plays
            && effect
                .layers
                .iter()
                .any(|layer| pictures.contains_key(&layer.src))
    });
    let Some((since, effect)) = playing else {
        return stack![card(), Pic::new(still, size)].into();
    };
    let time = crate::profile::cycle_time(effect, since.elapsed().as_millis() as u64);
    let scale = size.width / EFFECT_WIDTH;
    let mut layers = stack![card()];
    // The layer that begins it shows the still until its first frame, so
    // the preview doesn't go bare as it starts.
    let mut placeholder = Some(still);
    for layer in effect
        .layers
        .iter()
        .filter(|layer| crate::profile::layer_shown(layer, time))
    {
        let Some(picture) = pictures.get(&layer.src).filter(|picture| picture.width > 0) else {
            continue;
        };
        let height = (size.width * picture.height as f32 / picture.width as f32).round();
        let at = Rectangle::new(
            Point::new(layer.x as f32 * scale, layer.y as f32 * scale),
            Size::new(size.width, height),
        );
        if let Some(moving) = ctx.moving(&layer.src, size, at, false) {
            let still = placeholder.take().filter(|_| layer.start == 0);
            layers = layers.push(moving.forever().still(still));
        }
    }
    container(layers)
        .width(size.width)
        .height(size.height)
        .clip(true)
        .into()
}

/// The Shop's screen, in place of a conversation.
pub fn screen(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let shop = &ctx.state.shop;
    let catalog = shop.catalog.value.as_ref();
    let mut head = row![
        ctx.look.glyph(Icon::Shop, 22, theme.channel_read),
        text(tr("Shop"))
            .size(16)
            .font(SEMIBOLD)
            .color(theme.channel_white),
        Space::new().width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if let Some(count) = catalog.and_then(|catalog| catalog.orbs) {
        let ground = theme.wash(0.06);
        head = head.push(
            container(text(orbs(count)).size(14).font(SEMIBOLD).color(theme.text))
                .padding([4, 10])
                .style(move |_| rounded(ground, 12)),
        );
    }
    if ctx.state.discord_user.is_some() {
        head = head.push(
            controls::action(
                theme,
                tr("Wishlist"),
                Kind::Plain,
                Some(Message::Shop(Event::Wishlist)),
            )
            .small(),
        );
    }
    head = head.push(
        ctx.look
            .icon_button(Icon::Refresh, tr("Refresh"), input(ShopInput::Reload))
            .size(28.0, 18)
            .below(),
    );
    let head = container(head)
        .padding([0, 16])
        .height(48)
        .align_y(Alignment::Center);
    let line = bar(theme.line, Length::Fill, 1);
    let body: Element<'_, Message> = match catalog {
        None if shop.catalog.loading || shop.catalog.error.is_none() => {
            container(crate::form::coming(theme, tr("Loading...")))
                .padding(24)
                .height(Length::Fill)
                .into()
        }
        None => {
            let why = shop.catalog.error.clone().unwrap_or_default();
            container(
                column![
                    text(t(why)).size(14).color(theme.muted),
                    controls::action(
                        theme,
                        tr("Try Again"),
                        Kind::Primary,
                        Some(input(ShopInput::Reload))
                    ),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into()
        }
        Some(catalog) => catalog_view(ctx, catalog),
    };
    let mut screen = column![head, line];
    if shop.not_sold {
        screen = screen.push(
            container(
                text(tr("This item isn't in the Shop right now."))
                    .size(14)
                    .color(theme.muted),
            )
            .padding(Padding::ZERO.top(12.0).left(PAD).right(PAD)),
        );
    }
    screen
        .push(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A chip of the filters or the order, lit when chosen.
fn chip<'a>(ctx: Ctx<'a>, label: &'a str, on: bool, message: Message) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (lit, hover, accent) = (theme.wash(0.1), theme.hover, theme.accent);
    crate::widgets::press::press(
        label,
        crate::widgets::press::Role::Switch(on),
        theme.text,
        Some(message.clone()),
    )
    .round(16.0, -1.0)
    .wrap(
        button(text(label).size(14).font(MEDIUM).color(if on {
            theme.text
        } else {
            theme.secondary
        }))
        .padding([4, 12])
        .on_press(message)
        .style(move |_, status| {
            let fill = if on {
                lit
            } else if controls::lights(status) {
                hover
            } else {
                iced::Color::TRANSPARENT
            };
            let face = outlined(
                fill,
                if on { accent } else { iced::Color::TRANSPARENT },
                16.0,
            );
            button::Style {
                background: face.background,
                border: face.border,
                ..button::Style::default()
            }
        }),
    )
}

fn catalog_view<'a>(ctx: Ctx<'a>, catalog: &'a ShopCatalog) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shop = &ctx.state.shop;
    keep_stills(ctx, catalog);
    // The cards' previews play thriftily, and their frames stay to play
    // again while the Shop shows.
    let _thrifty = ctx.pictures.players.thrifty(FRAME_GAP);
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let field = iced::widget::text_input(tr("Search the Shop"), &shop.search)
        .size(16)
        .padding(0)
        .on_input(|words| input(ShopInput::Search(words)))
        .style(move |_, _| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection,
        });
    let ground = theme.sunken;
    let search = container(
        row![ctx.look.glyph(Icon::Search, 16, theme.secondary), field]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([0, 14])
    .height(40)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| outlined(ground, iced::Color::TRANSPARENT, 8.0));
    let mut filters = row![].spacing(6);
    for filter in ShopFilter::ALL {
        filters = filters.push(chip(
            ctx,
            filter_words(filter),
            shop.filter == filter,
            input(ShopInput::Filter(filter)),
        ));
    }
    let mut sorts = row![text(tr("Sort by")).size(14).color(theme.muted)]
        .spacing(6)
        .align_y(Alignment::Center);
    for sort in [ShopSort::Featured, ShopSort::PriceLow, ShopSort::PriceHigh] {
        sorts = sorts.push(chip(
            ctx,
            sort_words(sort),
            shop.sort == sort,
            input(ShopInput::Sort(sort)),
        ));
    }
    let nitro = nitro(ctx);
    let head = container(column![search, filters.wrap().vertical_spacing(6), sorts].spacing(12))
        .padding(PAD)
        .width(Length::Fill);
    let lines = lines(ctx);
    if lines.lines.is_empty() {
        return column![
            head,
            container(text(tr("No results found")).size(14).color(theme.muted)).padding([8.0, PAD]),
        ]
        .height(Length::Fill)
        .into();
    }
    // Only the cards in view and a little beyond are built: a catalog's
    // hundreds, each with its picture, made every view slow.
    let scroll = place(ctx.pointed.shop.scroll, ctx.look.window.height, lines.total);
    let (_, width) = columns(ctx);
    let mut rows = Rows::new(lines.total);
    for line in lines.between(
        scroll.offset - MARGIN,
        scroll.offset + scroll.height + MARGIN,
    ) {
        match &line.line {
            &Line::Heading(at) => {
                let category = &catalog.categories[at];
                rows.push(
                    crate::app::key(&format!("heading:{}", category.sku)),
                    line.top,
                    line.height,
                    heading(ctx, category),
                );
            }
            Line::Cards(places) => {
                for (column, place) in places.iter().enumerate() {
                    let product = place.of(catalog);
                    rows.place(
                        crate::app::key(&format!("{}:{}", place.0, product.sku)),
                        Rectangle::new(
                            Point::new(PAD + column as f32 * (width + GAP), line.top),
                            Size::new(width, line.height),
                        ),
                        card(ctx, catalog, product, nitro),
                    );
                }
            }
        }
    }
    let list = crate::widgets::Settle::new(
        scroll_view(rows)
            .id(iced::widget::Id::new(LIST))
            .on_scroll(|viewport| Message::Shop(Event::Scrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::Shop(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
    );
    column![head, list].height(Length::Fill).into()
}

/// A category's name and what Discord says of it over its banner, cut to
/// the cards' width: in white on a dark ground whatever the theme, so they
/// read before it comes, and if it never does.
fn banner_heading<'a>(
    ctx: Ctx<'a>,
    category: &'a ShopCategory,
    banner: &'a str,
) -> Element<'a, Message> {
    let (count, width) = columns(ctx);
    let size = Size::new(count as f32 * (width + GAP) - GAP, BANNER);
    let art = ctx.shot(
        Shot::new(ctx.state.pictures.get(banner), size)
            .radius(12.0)
            .bare(),
    );
    let mut words = column![
        elide(category.name.as_str())
            .size(20)
            .font(BOLD)
            .color(iced::Color::WHITE)
    ]
    .spacing(2);
    if !category.summary.is_empty() {
        words = words.push(
            elide(category.summary.as_str())
                .size(14)
                .color(iced::Color::from_rgb8(0xDD, 0xDD, 0xE2)),
        );
    }
    let shade = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
        .add_stop(0.0, iced::Color::from_rgba8(0, 0, 0, 0.1))
        .add_stop(1.0, iced::Color::from_rgba8(0, 0, 0, 0.8));
    let words = container(words)
        .padding([12, 16])
        .width(size.width)
        .height(size.height)
        .align_y(Alignment::End)
        .style(move |_| iced::widget::container::Style {
            background: Some(iced::Background::Gradient(shade.into())),
            border: iced::Border::default().rounded(12),
            ..Default::default()
        });
    container(
        container(stack![art, words])
            .width(size.width)
            .height(size.height)
            .style(|_| rounded(iced::Color::from_rgb8(0x1C, 0x1C, 0x20), 12)),
    )
    .padding(Padding {
        top: HEADING_BANNER - BANNER,
        left: PAD,
        ..Padding::ZERO
    })
    .into()
}

/// A category's name and what Discord says of it, each on one line; over
/// its banner when it has one.
fn heading<'a>(ctx: Ctx<'a>, category: &'a ShopCategory) -> Element<'a, Message> {
    if let Some(banner) = &category.banner {
        return banner_heading(ctx, category, banner);
    }
    let theme = ctx.look.theme;
    let mut words = column![
        elide(category.name.as_str())
            .size(20)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(2);
    if !category.summary.is_empty() {
        words = words.push(
            elide(category.summary.as_str())
                .size(14)
                .color(theme.secondary),
        );
    }
    container(words)
        .padding(Padding {
            top: 12.0,
            right: PAD,
            bottom: 0.0,
            left: PAD,
        })
        .into()
}

/// A product by where it lies in the catalog: its category's place, and its
/// own in it.
#[derive(Clone, Copy, Debug)]
struct Place(usize, usize);

impl Place {
    fn of(self, catalog: &ShopCatalog) -> &ShopProduct {
        &catalog.categories[self.0].products[self.1]
    }
}

/// A line of the Shop's list: a category's heading, by its place in the
/// catalog, or a row of cards.
#[derive(Debug)]
enum Line {
    Heading(usize),
    Cards(Box<[Place]>),
}

/// A line where it goes in the list.
#[derive(Debug)]
struct Placed {
    top: f32,
    height: f32,
    line: Line,
}

/// The list's lines, and its height in all.
#[derive(Debug)]
struct Lines {
    made_from: MadeFrom,
    lines: Vec<Placed>,
    total: f32,
}

impl Lines {
    /// Those with any part between `from` and `to`.
    fn between(&self, from: f32, to: f32) -> &[Placed] {
        let first = self
            .lines
            .partition_point(|line| line.top + line.height <= from);
        let end = self.lines.partition_point(|line| line.top < to);
        &self.lines[first..end.max(first)]
    }
}

/// All the lines are made from: another makes others.
#[derive(Debug, PartialEq)]
struct MadeFrom {
    /// The catalog, by the count of those shown and where it lies.
    catalog: (u64, usize, usize),
    columns: usize,
    nitro: bool,
    filter: ShopFilter,
    sort: ShopSort,
    search: String,
    variants: HashMap<String, String>,
}

fn catalog_of(shop: &Shop) -> (u64, usize, usize) {
    let categories = shop
        .catalog
        .value
        .as_ref()
        .map_or(&[][..], |catalog| catalog.categories.as_slice());
    (
        shop.catalogs,
        categories.as_ptr() as usize,
        categories.len(),
    )
}

impl MadeFrom {
    /// Whether nothing it's of changed since.
    fn holds(&self, shop: &Shop, columns: usize, nitro: bool) -> bool {
        self.catalog == catalog_of(shop)
            && self.columns == columns
            && self.nitro == nitro
            && self.filter == shop.filter
            && self.sort == shop.sort
            && self.search == shop.search
            && self.variants == shop.variants
    }
}

/// How many cards go in a row, and how wide each is: as many as fit at
/// [`CARD`], the room left over shared among them.
fn columns(ctx: Ctx<'_>) -> (usize, f32) {
    let sides =
        crate::free_layout::left_width(ctx.layout) + crate::free_layout::right_width(ctx.layout);
    let room = (ctx.look.window.width - sides - 2.0 * PAD).max(CARD);
    let count = ((room + GAP) / (CARD + GAP)).floor().max(1.0);
    (count as usize, ((room + GAP) / count - GAP).floor())
}

/// The list's lines, each in its place, and its height in all: worked out
/// from the products shown alone, every card one height, so nothing out of
/// view is built to know where it goes. Every view and every message need
/// them, so they're made once for each catalog, search, order and width.
fn lines(ctx: Ctx<'_>) -> Rc<Lines> {
    let shop = &ctx.state.shop;
    let (columns, _) = columns(ctx);
    let nitro = nitro(ctx);
    let mut kept = ctx.pointed.shop.kept.borrow_mut();
    if let Some(kept) = &*kept
        && kept.made_from.holds(shop, columns, nitro)
    {
        return Rc::clone(kept);
    }
    let lines = Rc::new(made(shop, columns, nitro));
    *kept = Some(Rc::clone(&lines));
    lines
}

fn made(shop: &Shop, columns: usize, nitro: bool) -> Lines {
    let mut lines = Vec::new();
    let mut top = 0.0;
    let categories = shop
        .catalog
        .value
        .as_ref()
        .map_or(&[][..], |catalog| catalog.categories.as_slice());
    // By where each lies: a product can be in two categories.
    let places: HashMap<*const ShopProduct, Place> = categories
        .iter()
        .enumerate()
        .flat_map(|(at, category)| {
            let products = category.products.iter().enumerate();
            products.map(move |(place, product)| (std::ptr::from_ref(product), Place(at, place)))
        })
        .collect();
    for section in shop.sections(nitro) {
        let category = section.category.and_then(|category| {
            let same = |one: &ShopCategory| std::ptr::eq(one, category);
            categories.iter().position(same)
        });
        if let Some(at) = category {
            let category = &categories[at];
            let height = if category.banner.is_some() {
                HEADING_BANNER
            } else if category.summary.is_empty() {
                HEADING
            } else {
                HEADING_SUMMARY
            };
            lines.push(Placed {
                top,
                height,
                line: Line::Heading(at),
            });
            top += height + GAP;
        }
        for row in section.products.chunks(columns) {
            lines.push(Placed {
                top,
                height: CARD_HEIGHT,
                line: Line::Cards(
                    row.iter()
                        .filter_map(|product| places.get(&std::ptr::from_ref(*product)).copied())
                        .collect(),
                ),
            });
            top += CARD_HEIGHT + GAP;
        }
    }
    Lines {
        made_from: MadeFrom {
            catalog: catalog_of(shop),
            columns,
            nitro,
            filter: shop.filter,
            sort: shop.sort,
            search: shop.search.clone(),
            variants: shop.variants.clone(),
        },
        lines,
        total: top + PAD - GAP,
    }
}

/// Where the list, `total` tall, is scrolled to: no further than its end,
/// which comes nearer as a wider window fits more cards in a row.
fn place(scroll: Option<Scroll>, window: f32, total: f32) -> Scroll {
    let mut scroll = scroll.unwrap_or(Scroll::new(window));
    scroll.offset = scroll.offset.clamp(0.0, (total - scroll.height).max(0.0));
    scroll
}

/// The swatches of `product`'s group, at most `most` and then how many more,
/// its own ringed and always among them, each `side` across with its word as
/// its tooltip; and how wide they are in all. A press shows that one, and
/// buys nothing. None for a product sold alone.
fn swatches<'a>(
    ctx: Ctx<'a>,
    catalog: &'a ShopCatalog,
    product: &'a ShopProduct,
    side: f32,
    most: usize,
) -> Option<(Vec<Element<'a, Message>>, f32)> {
    const MORE: f32 = 22.0;
    let theme = ctx.look.theme;
    let variants = catalog.variants(product);
    if variants.len() < 2 {
        return None;
    }
    let mut shown = variants.clone();
    let more = if variants.len() > most {
        shown.truncate(most.saturating_sub(1).max(1));
        if !shown.iter().any(|one| one.sku == product.sku)
            && let Some(last) = shown.last_mut()
        {
            *last = product;
        }
        variants.len() - shown.len()
    } else {
        0
    };
    let mut width = shown.len() as f32 * (side + SWATCH_GAP) - SWATCH_GAP;
    let mut row: Vec<Element<'a, Message>> = Vec::with_capacity(shown.len() + 1);
    for one in shown {
        let Some(variant) = &one.variant else {
            continue;
        };
        let chosen = one.sku == product.sku;
        let fill = variant.colour.map_or(theme.faint, crate::style::hex);
        let edge = if chosen { theme.text } else { theme.wash(0.25) };
        let swatch = crate::widgets::press::press(
            variant.label.as_str(),
            crate::widgets::press::Role::Switch(chosen),
            theme.text,
            Some(input(ShopInput::Variant(one.sku.clone()))),
        )
        .round(side / 2.0, -1.0)
        .wrap(
            button(Space::new())
                .padding(0)
                .width(side)
                .height(side)
                .on_press(input(ShopInput::Variant(one.sku.clone())))
                .style(move |_, status| {
                    let lit = chosen || controls::lights(status);
                    button::Style {
                        background: Some(fill.into()),
                        border: iced::Border {
                            color: edge,
                            width: if lit { 2.0 } else { 1.0 },
                            radius: (side / 2.0).into(),
                        },
                        ..button::Style::default()
                    }
                }),
        );
        row.push(
            iced::widget::tooltip(
                swatch,
                controls::tip(theme, variant.label.as_str()),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6)
            .into(),
        );
    }
    if more > 0 {
        width += SWATCH_GAP + MORE;
        row.push(
            container(text(format!("+{more}")).size(11).color(theme.muted))
                .width(MORE)
                .into(),
        );
    }
    Some((row, width))
}

/// A product's card: its preview, its name, and its price or Owned; a group
/// of variants has one card, its swatches beside its kind.
fn card<'a>(
    ctx: Ctx<'a>,
    catalog: &'a ShopCatalog,
    product: &'a ShopProduct,
    nitro: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let owned = catalog.owns(product);
    let backdrop = theme.wash(0.04);
    let mut tags = row![].spacing(4);
    if product.nitro_only {
        tags = tags.push(tag(ctx, tr("Nitro exclusive")));
    }
    if product.standard.orbs.is_some() && product.standard.money.is_none() {
        tags = tags.push(tag(ctx, tr("Orbs Exclusive")));
    }
    let swatches = swatches(ctx, catalog, product, SWATCH, SWATCHES);
    let beside = swatches.as_ref().map_or(0.0, |(_, width)| width + 6.0);
    // Its preview plays while it's in view (`Animated` rests out of it).
    let face = column![
        stack![
            container(preview(ctx, product, Slot::Card, true))
                .width(Length::Fill)
                .height(PREVIEW)
                .center(Length::Fill)
                .clip(true)
                .style(move |_| rounded(backdrop, 8)),
            container(tags.wrap().vertical_spacing(4)).padding(6),
        ],
        elide(product.name.as_str())
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text),
        container(elide(kind_words(product.kind)).size(12).color(theme.muted))
            .padding(Padding::ZERO.right(beside)),
        elide(price_words(catalog, product, nitro))
            .size(14)
            .font(if owned { MEDIUM } else { SEMIBOLD })
            .color(if owned { theme.secondary } else { theme.text }),
    ]
    .spacing(4)
    .padding(8);
    let (ground, hover) = (theme.raised, theme.hover);
    let card = crate::widgets::press::key_button(
        product.name.as_str(),
        theme.text,
        8.0,
        Some(input(ShopInput::Details(Some(product.sku.clone())))),
        button(face)
            .width(Length::Fill)
            .height(CARD_HEIGHT)
            .padding(0)
            .on_press(input(ShopInput::Details(Some(product.sku.clone()))))
            .style(move |_, status| {
                let fill = if controls::lights(status) {
                    hover
                } else {
                    ground
                };
                let mut style = button::Style::default().with_background(fill);
                style.border = iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                };
                style
            }),
    );
    let Some((swatches, _)) = swatches else {
        return card;
    };
    // Over the card, not in it: a press on one isn't the card's.
    let swatches = container(row(swatches).spacing(SWATCH_GAP).align_y(Alignment::Center))
        .height(CARD_HEIGHT)
        .width(Length::Fill)
        .align_x(Alignment::End)
        .padding(Padding::ZERO.top(KIND_LINE).right(8.0));
    stack![card, swatches].into()
}

fn tag<'a>(ctx: Ctx<'a>, words: &'a str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.wash(0.08);
    container(text(words).size(11).font(SEMIBOLD).color(theme.secondary))
        .padding([1, 6])
        .style(move |_| rounded(ground, 4))
        .into()
}

/// A dialog's width: `most`, less in a narrow window (or at a large zoom),
/// down to [`LEAST`]; the dialog's frame keeps it inside the window all the
/// same, and what it holds wraps, or ends in "…", to fit.
pub(crate) fn dialog_width(most: f32, window: f32) -> f32 {
    (window - 48.0).clamp(LEAST, most)
}

/// The details or the checkout, over the dimmed window, while one is open.
pub fn view(ctx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let shop = &ctx.state.shop;
    let catalog = shop.catalog.value.as_ref()?;
    let _thrifty = ctx.pictures.players.thrifty(FRAME_GAP);
    if let Some(checkout) = &shop.checkout {
        let (_, product) = catalog.product(&checkout.sku)?;
        let width = dialog_width(CHECKOUT, ctx.look.window.width);
        return Some(dialog(
            ctx.look.theme,
            checkout_view(ctx, catalog, product, checkout),
            width,
            input(ShopInput::CloseCheckout),
        ));
    }
    let (category, product) = catalog.product(shop.details.as_deref()?)?;
    let width = dialog_width(DETAILS, ctx.look.window.width);
    Some(dialog(
        ctx.look.theme,
        details_view(ctx, catalog, &category.name, product),
        width,
        input(ShopInput::Details(None)),
    ))
}

pub(crate) fn close_button<'a>(ctx: Ctx<'a>, message: Option<Message>) -> Element<'a, Message> {
    ctx.look
        .icon_button(Icon::X, tr("Close"), message)
        .below()
        .into()
}

fn details_view<'a>(
    ctx: Ctx<'a>,
    catalog: &'a ShopCatalog,
    category: &'a str,
    product: &'a ShopProduct,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shop = &ctx.state.shop;
    let nitro = nitro(ctx);
    let owned = catalog.owns(product);
    let backdrop = theme.wash(0.04);
    let mut part = column![
        row![
            column![
                text(product.name.clone())
                    .size(20)
                    .font(BOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(format!("{} · {category}", kind_words(product.kind)))
                    .size(12)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
            .width(Length::Fill),
            close_button(ctx, Some(input(ShopInput::Details(None)))),
        ],
        container(preview(ctx, product, Slot::Details, true))
            .width(Length::Fill)
            .height(240)
            .center(Length::Fill)
            .clip(true)
            .style(move |_| rounded(backdrop, 12)),
    ]
    .spacing(12)
    .padding(20);
    if let Some((swatches, _)) = swatches(ctx, catalog, product, LARGE_SWATCH, usize::MAX) {
        part = part.push(row(swatches).spacing(8).wrap().vertical_spacing(8));
    }
    if !product.summary.is_empty() {
        part = part.push(paragraph(product.summary.clone(), 14, theme.text));
    }
    if product.kind == ShopKind::Bundle && !product.items.is_empty() {
        let names: Vec<&str> = product
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        part = part.push(paragraph(
            t(format!("Includes: {}", names.join(", "))),
            14,
            theme.secondary,
        ));
    }
    // The prices: this account's, and Nitro's or Orbs' where they differ.
    let mut prices = column![].spacing(4);
    let line = |label: &'a str, value: String| total_line(ctx, label, value, false);
    if let Some(price) = &product.standard.money {
        prices = prices.push(line(
            tr("Price"),
            money(price.amount as i64, &price.currency, price.exponent),
        ));
    }
    if let Some(price) = product.nitro.as_ref().and_then(|tier| tier.money.as_ref()) {
        prices = prices.push(line(
            tr("With Nitro"),
            money(price.amount as i64, &price.currency, price.exponent),
        ));
    }
    if let Some(count) = product.tier(nitro).orbs.or(product.standard.orbs) {
        prices = prices.push(line(tr("Orbs"), orbs(count)));
    }
    if let Some(count) = catalog.orbs {
        prices = prices.push(line(tr("Your Orbs"), orbs(count)));
    }
    if let Some(ends) = product.ends {
        let days = ends.saturating_sub(backcord_core::clock::now_ms()) / 86_400_000;
        let words = if days == 0 {
            tr("Last day to buy").to_owned()
        } else if days == 1 {
            tr("1 day left").to_owned()
        } else {
            t(format!("{days} days left"))
        };
        prices = prices.push(text(words).size(12).color(theme.muted));
    }
    if product.nitro_only && !nitro {
        prices = prices.push(text(tr("Nitro exclusive")).size(12).color(theme.muted));
    }
    part = part.push(prices);
    let mut buttons = row![].spacing(8);
    let checkout = |pay, gift| {
        input(ShopInput::Checkout {
            sku: product.sku.clone(),
            pay,
            gift,
        })
    };
    if owned {
        let busy = shop.using.is_some();
        buttons = buttons.push(controls::action(
            theme,
            tr("Use Now"),
            Kind::Primary,
            (!busy).then(|| input(ShopInput::Use(product.sku.clone()))),
        ));
    } else {
        let can_buy = product.tier(nitro).money.is_some() && (!product.nitro_only || nitro);
        buttons = buttons.push(controls::action(
            theme,
            tr("Buy"),
            Kind::Primary,
            can_buy.then(|| checkout(ShopPay::Money, false)),
        ));
        // As the card and the price line say: Nitro's own Orbs price too,
        // and what only Nitro may have isn't claimed without it.
        if product.tier(nitro).orbs.or(product.standard.orbs).is_some() {
            buttons = buttons.push(controls::action(
                theme,
                tr("Claim with Orbs"),
                Kind::Plain,
                (!product.nitro_only || nitro).then(|| checkout(ShopPay::Orbs, false)),
            ));
        }
    }
    if product.standard.money.is_some() {
        buttons = buttons.push(controls::action(
            theme,
            tr("Buy Gift"),
            Kind::Plain,
            Some(checkout(ShopPay::Money, true)),
        ));
    }
    // Local Decoration: worn here alone, free.
    if product.kind == ShopKind::Decoration && ctx.layout.prefs.local_decoration_on.unwrap_or(false)
    {
        let sku = product
            .items
            .first()
            .map_or_else(|| product.sku.clone(), |item| item.sku.clone());
        let worn = ctx.layout.prefs.local_decoration.as_deref() == Some(sku.as_str());
        buttons = buttons.push(controls::action(
            theme,
            if worn {
                tr("Remove Local Decoration")
            } else {
                tr("Wear Locally")
            },
            Kind::Plain,
            Some(Message::Shop(Event::WearLocally((!worn).then_some(sku)))),
        ));
    }
    part = part.push(buttons.wrap().vertical_spacing(8));
    if shop.used {
        part = part.push(
            text(tr("It's on your profile now."))
                .size(14)
                .color(theme.secondary),
        );
    }
    if let Some(why) = &shop.use_error {
        part = part.push(paragraph(t(why), 14, theme.danger_text));
    }
    scrolled(part)
}

fn checkout_view<'a>(
    ctx: Ctx<'a>,
    catalog: &'a ShopCatalog,
    product: &'a ShopProduct,
    checkout: &'a Checkout,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let nitro = nitro(ctx);
    let sending = checkout.stage == CheckoutStage::Sending;
    let title = if checkout.gift {
        tr("Buy Gift")
    } else if checkout.pay == ShopPay::Orbs {
        tr("Claim with Orbs")
    } else {
        tr("Checkout")
    };
    let label = |words: &'a str| {
        text(words)
            .size(12)
            .font(BOLD)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph)
    };
    // The product's name wraps beside its picture, which keeps its room.
    let mut part = column![
        row![
            text(title)
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill),
            close_button(ctx, (!sending).then(|| input(ShopInput::CloseCheckout))),
        ]
        .spacing(8),
        row![
            preview(ctx, product, Slot::Checkout, true),
            column![
                text(product.name.clone())
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
                elide(kind_words(product.kind)).size(12).color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(14)
    .padding(20)
    .width(Length::Fill);
    if let CheckoutStage::Done { gift_code } = &checkout.stage {
        part = part.push(
            text(tr("Purchase Complete!"))
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
        if let Some(code) = gift_code {
            let link = format!("{GIFT_LINK}{code}");
            part = part
                .push(paragraph(
                    tr("Send this link to your friend: it's their gift."),
                    14,
                    theme.secondary,
                ))
                .push(
                    row![
                        paragraph(link.clone(), 14, theme.text),
                        controls::action(
                            theme,
                            tr("Copy"),
                            Kind::Plain,
                            Some(Message::Shop(Event::Copy(link))),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
        }
        let mut buttons = Vec::new();
        if !checkout.gift {
            // How putting it on went, as in the details.
            let shop = &ctx.state.shop;
            if shop.used {
                part = part.push(paragraph(
                    tr("It's on your profile now."),
                    14,
                    theme.secondary,
                ));
            }
            if let Some(why) = &shop.use_error {
                part = part.push(paragraph(t(why), 14, theme.danger_text));
            }
            // Once the catalog says it's owned, and one at a time.
            let usable = shop.using.is_none() && catalog.owns(product);
            buttons.push(
                controls::action(
                    theme,
                    tr("Use Now"),
                    Kind::Plain,
                    usable.then(|| input(ShopInput::Use(product.sku.clone()))),
                )
                .into(),
            );
        }
        buttons.push(
            controls::action(
                theme,
                tr("Close"),
                Kind::Primary,
                Some(input(ShopInput::CloseCheckout)),
            )
            .into(),
        );
        return scrolled(part.push(button_row(buttons)));
    }
    if checkout.gift {
        part = part.push(label(tr("SEND TO")));
        part = part.push(friends(ctx, checkout));
    }
    match checkout.pay {
        ShopPay::Orbs => {
            let price = product
                .tier(nitro)
                .orbs
                .or(product.standard.orbs)
                .unwrap_or(0);
            let balance = catalog.orbs.unwrap_or(0);
            let mut lines = column![
                total_line(ctx, tr("Price"), orbs(price), false),
                total_line(ctx, tr("Your Orbs"), orbs(balance), false),
            ]
            .spacing(6);
            if balance >= price {
                lines = lines.push(total_line(
                    ctx,
                    tr("Left after"),
                    orbs(balance - price),
                    true,
                ));
            } else {
                lines = lines.push(paragraph(tr("Not enough Orbs"), 14, theme.danger_text));
            }
            part = part.push(lines);
        }
        ShopPay::Money => {
            part = part.push(label(tr("PAYMENT METHOD")));
            part = part.push(methods(ctx, catalog, checkout));
            part = part.push(invoice(ctx, product, checkout));
        }
    }
    part = part.push(paragraph(terms(checkout.pay), 12, theme.muted));
    match &checkout.stage {
        CheckoutStage::Sending => {
            part = part.push(paragraph(tr("Waiting for Discord..."), 14, theme.secondary));
        }
        CheckoutStage::Authenticate { .. } => {
            part = part.push(
                column![
                    paragraph(
                        tr("Your bank needs to confirm this payment. Finish it on Discord's page in your browser; BACKCORD doesn't charge again."),
                        14,
                        theme.text,
                    ),
                    controls::action(
                        theme,
                        tr("Open Discord's Page"),
                        Kind::Plain,
                        Some(input(ShopInput::Authenticate)),
                    ),
                ]
                .spacing(8),
            );
        }
        CheckoutStage::Failed { why, unsure } => {
            part = part.push(paragraph(t(why), 14, theme.danger_text));
            if *unsure {
                part = part.push(paragraph(
                    tr("Discord didn't answer, so it may have gone through. Check your email or billing history before buying again: a new Buy here is this same purchase, which Discord charges once."),
                    14,
                    theme.secondary,
                ));
            }
        }
        CheckoutStage::Review | CheckoutStage::Done { .. } => {}
    }
    let ready = checkout.ready(catalog, nitro);
    part = part.push(checkout_buttons(
        ctx,
        checkout.pay,
        (!sending).then(|| input(ShopInput::CloseCheckout)),
        ready.then(|| input(ShopInput::Buy)),
    ));
    scrolled(part)
}

/// Discord's terms, as its checkout says them before its button.
pub(crate) fn terms(pay: ShopPay) -> &'static str {
    match pay {
        ShopPay::Money => tr(
            "By clicking 'Buy', you agree to Discord's Paid Services Terms. Buying an item from the Shop means you're buying a limited license to use it on Discord. This purchase is non-refundable.",
        ),
        ShopPay::Orbs => tr(
            "By clicking 'Claim with Orbs', you agree to Discord's Paid Services Terms. Claiming an item from the Shop means you're claiming a limited license to use it on Discord. Orbs redemptions are non-refundable.",
        ),
    }
}

/// The checkout's Cancel and Buy (or Claim with Orbs), at its end; one
/// under the other where they don't fit side by side.
pub(crate) fn checkout_buttons<'a>(
    ctx: Ctx<'a>,
    pay: ShopPay,
    cancel: Option<Message>,
    buy: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let label = match pay {
        ShopPay::Money => tr("Buy"),
        ShopPay::Orbs => tr("Claim with Orbs"),
    };
    button_row(vec![
        controls::action(theme, tr("Cancel"), Kind::Ghost, cancel).into(),
        controls::action(theme, label, Kind::Primary, buy).into(),
    ])
}

/// A dialog's buttons at its right, wrapping onto another line rather
/// than past its edge.
pub(crate) fn button_row(buttons: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        iced::widget::Row::with_children(buttons)
            .spacing(8)
            .wrap()
            .vertical_spacing(8)
            .align_x(Alignment::End),
    )
    .width(Length::Fill)
    .align_right(Length::Fill)
    .into()
}

/// Words that wrap to the room they have, a long word (an address, a link)
/// broken where it must be.
pub(crate) fn paragraph<'a>(
    words: impl text::IntoFragment<'a>,
    size: u32,
    color: iced::Color,
) -> Element<'a, Message> {
    text(words)
        .size(size)
        .color(color)
        .wrapping(text::Wrapping::WordOrGlyph)
        .width(Length::Fill)
        .into()
}

/// A dialog's parts, scrolling when they're taller than the window leaves
/// them.
fn scrolled<'a>(part: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    scroll_view(part).height(Length::Shrink).into()
}

/// A line of a price: what it is, cut with "…" where the room runs out, and
/// the amount, which is never cut.
pub(crate) fn total_line<'a>(
    ctx: Ctx<'a>,
    label: &'a str,
    value: String,
    strong: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    row![
        container(
            elide(label)
                .size(14)
                .font(if strong { SEMIBOLD } else { MEDIUM })
                .color(if strong { theme.text } else { theme.secondary })
        )
        .width(Length::Fill),
        text(value)
            .size(14)
            .font(if strong { BOLD } else { SEMIBOLD })
            .color(theme.text)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

/// The saved payment methods to choose from, one Discord can't charge
/// greyed, and Add Payment Method, which opens Discord's billing page.
fn methods<'a>(
    ctx: Ctx<'a>,
    catalog: &'a ShopCatalog,
    checkout: &'a Checkout,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let sending = checkout.stage == CheckoutStage::Sending;
    let mut list = column![].spacing(6);
    if catalog.sources.is_empty() {
        list = list.push(paragraph(
            tr("You have no saved payment method."),
            14,
            theme.muted,
        ));
    }
    for method in &catalog.sources {
        let chosen = checkout.source.as_deref() == Some(method.id.as_str());
        let mut words = method_words(method);
        if method.invalid {
            words = format!("{words} · {}", tr("Invalid"));
        }
        let (ground, hover, accent) = (theme.sunken, theme.hover, theme.accent);
        let dot = if chosen { Icon::Check } else { Icon::Square };
        list = list.push(crate::widgets::press::key_row(
            words.clone(),
            crate::widgets::press::Role::Option { chosen },
            theme.text,
            (!method.invalid && !sending).then(|| input(ShopInput::Source(method.id.clone()))),
            button(
                row![
                    ctx.look
                        .glyph(dot, 16, if chosen { theme.accent } else { theme.muted }),
                    paragraph(
                        words,
                        14,
                        if method.invalid {
                            theme.muted
                        } else {
                            theme.text
                        }
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press_maybe(
                (!method.invalid && !sending).then(|| input(ShopInput::Source(method.id.clone()))),
            )
            .style(move |_, status| {
                let fill = if controls::lights(status) {
                    hover
                } else {
                    ground
                };
                let face = outlined(
                    fill,
                    if chosen {
                        accent
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    8.0,
                );
                button::Style {
                    background: face.background,
                    border: face.border,
                    ..button::Style::default()
                }
            }),
        ));
    }
    list = list.push(controls::action(
        theme,
        tr("Add Payment Method"),
        Kind::Ghost,
        Some(input(ShopInput::AddPaymentMethod)),
    ));
    list.into()
}

/// What Discord says it would charge: the subtotal, the taxes and the
/// total, in the currency it charges.
fn invoice<'a>(
    ctx: Ctx<'a>,
    product: &'a ShopProduct,
    checkout: &'a Checkout,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    if checkout.source.is_none() {
        return Space::new().into();
    }
    if let Some(why) = &checkout.invoice.error {
        return paragraph(t(why), 14, theme.danger_text);
    }
    let Some(invoice) = checkout
        .invoice
        .value
        .as_ref()
        .filter(|_| !checkout.invoice.loading)
    else {
        return paragraph(tr("Getting the price..."), 14, theme.muted);
    };
    // The exponent of the currency charged, from the product's prices.
    let exponent = std::iter::once(&product.standard)
        .chain(product.nitro.as_ref())
        .flat_map(|tier| {
            tier.money
                .iter()
                .chain(tier.by_source.iter().map(|(_, price)| price))
        })
        .find(|price| price.currency == invoice.currency && price.currency != ORBS)
        .map_or(2, |price| price.exponent);
    let amount = |value: i64| money(value, &invoice.currency, exponent);
    let mut lines = column![total_line(
        ctx,
        tr("Subtotal"),
        amount(invoice.subtotal),
        false
    ),]
    .spacing(6);
    if invoice.tax_inclusive {
        lines = lines.push(total_line(
            ctx,
            tr("Taxes included"),
            amount(invoice.tax),
            false,
        ));
    } else {
        lines = lines.push(total_line(ctx, tr("Tax"), amount(invoice.tax), false));
    }
    lines = lines.push(bar(theme.line, Length::Fill, 1));
    lines = lines.push(total_line(
        ctx,
        tr("Total Due"),
        format!(
            "{} ({})",
            amount(invoice.total),
            invoice.currency.to_uppercase()
        ),
        true,
    ));
    lines.into()
}

/// The friends to give it to, the one chosen lit, and what Discord said of
/// them.
fn friends<'a>(ctx: Ctx<'a>, checkout: &'a Checkout) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let sending = checkout.stage == CheckoutStage::Sending;
    let mut list = column![].spacing(2);
    for friend in &ctx.state.friends {
        let chosen = checkout.gift_to.as_deref() == Some(friend.id.as_str());
        let (lit, hover) = (theme.wash(0.1), theme.hover);
        list = list.push(crate::widgets::press::key_row(
            friend.name.as_str(),
            crate::widgets::press::Role::Option { chosen },
            theme.text,
            (!sending).then(|| input(ShopInput::GiftTo(friend.id.clone()))),
            button(
                row![
                    ctx.avatar(friend.avatar.as_deref(), &friend.name, 24.0, 12.0, 1.0),
                    elide(friend.name.as_str()).size(14).color(theme.text),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([4, 8])
            .on_press_maybe((!sending).then(|| input(ShopInput::GiftTo(friend.id.clone()))))
            .style(move |_, status| {
                let fill = if chosen {
                    lit
                } else if controls::lights(status) {
                    hover
                } else {
                    iced::Color::TRANSPARENT
                };
                button::Style::default().with_background(fill)
            }),
        ));
    }
    if ctx.state.friends.is_empty() {
        list = list.push(paragraph(tr("No friends yet"), 14, theme.muted));
    }
    let said: Option<Element<'a, Message>> = match (&checkout.gift_to, &checkout.gift_valid) {
        (Some(_), None) => Some(paragraph(tr("Checking..."), 12, theme.muted)),
        (Some(_), Some(Ok(false))) => Some(paragraph(
            tr("They can't receive this gift."),
            12,
            theme.danger_text,
        )),
        (Some(_), Some(Err(why))) => Some(paragraph(t(why), 12, theme.danger_text)),
        _ => None,
    };
    let ground = theme.sunken;
    let mut part = column![
        container(scroll_view(list.padding(Padding::ZERO.right(12))).height(Length::Shrink))
            .max_height(160)
            .padding(4)
            .style(move |_| rounded(ground, 8))
    ]
    .spacing(4);
    if let Some(said) = said {
        part = part.push(said);
    }
    part.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_read_as_discords_checkout_writes_them() {
        assert_eq!(money(599, "eur", 2), "€5.99");
        assert_eq!(money(123_456, "usd", 2), "$1,234.56");
        assert_eq!(money(1999, "pln", 2), "19.99 PLN");
        assert_eq!(money(500, "jpy", 0), "¥500");
        assert_eq!(money(-5, "eur", 2), "-€0.05");
        // An exponent no currency has reads as next to nothing, no overflow.
        assert!(money(599, "eur", 30).ends_with("0599"));
        assert_eq!(orbs(1200), "1,200 Orbs");
        let card = PaymentMethod {
            id: "1".into(),
            kind: 1,
            brand: Some("visa".into()),
            last_4: Some("4242".into()),
            email: None,
            invalid: false,
            default: true,
        };
        assert_eq!(method_words(&card), "Visa ending in 4242");
        let paypal = PaymentMethod {
            kind: 2,
            brand: None,
            last_4: None,
            email: Some("a@b.c".into()),
            ..card
        };
        assert_eq!(method_words(&paypal), "PayPal (a@b.c)");
    }
}
