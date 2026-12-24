//! The full profile's Wishlist tab: how many things are on it, a way to the
//! Shop, and a tile for each, previewed as the Shop previews it but on
//! nobody: a decoration round a blank avatar, a nameplate in a small member
//! list, an effect or a frame on a blank card, a bundle as its parts. A
//! click opens the item in the Shop. Only the tiles in view and a little
//! beyond are built, and only those in view play; see
//! docs/discord/people.md.

use std::time::Instant;

use backcord_core::{
    application::{Action, DmScreen, Navigation, ShopInput},
    chat::{ShopKind, ShopProduct, Wishlist, WishlistItem},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Padding, Point, Radians, Rectangle, Size, Task, Theme,
    Vector,
    advanced::{
        Layout, Shell, Widget,
        image::{FilterMethod, Handle, Image},
        layout, mouse, renderer,
        widget::Tree,
    },
    widget::{Space, button, column, container, row, scrollable::Viewport, stack, text},
    window,
};

use super::{
    Event, Shown,
    look::{Inks, Tab},
};
use crate::{
    app::{App, Message},
    controls::{self, Kind, action, placed},
    ctx::Ctx,
    fonts::SEMIBOLD,
    pictures::Icon,
    style::{faded, rounded},
    sync::{MARGIN, Scroll},
    theme::rgb,
    widgets::{
        At, Hooks, Inner, Pic, PlateRow, Renderer, Wrap, motion,
        press::key_button,
        scroll_view,
        skeleton::bone,
        sorted::{Slots, Sorted},
    },
};

/// The room between tiles, and a tile's corners.
const GAP: f32 = 16.0;
const RADIUS: f32 = 10.0;
/// At most this many tiles to a row, fewer where one would be narrower than
/// the least.
const ACROSS: usize = 3;
const LEAST: f32 = 96.0;
/// The room kept beside them, and what a lifted tile takes
/// above the first row.
const BAR: f32 = 8.0;
const TOP: f32 = 4.0;
/// How far a tile rises under the pointer.
const LIFT: f32 = 3.0;
/// The list of tiles.
const LIST: &str = "profile-wishlist";

/// Whose wishlist shows, where it's scrolled to and what its tiles show.
#[derive(Debug, Default)]
pub struct Shelf {
    of: Option<String>,
    scroll: Option<Scroll>,
    pictures: Vec<String>,
    /// The place of the item being dragged, which is built wherever the
    /// list is scrolled.
    pub lifted: Option<usize>,
}

impl Shelf {
    pub fn scrolled(&mut self, viewport: Viewport) {
        self.scroll = Some(Scroll::of(viewport));
    }

    /// The pictures its tiles in view and near show.
    pub fn pictures(&self) -> &[String] {
        &self.pictures
    }

    /// Where `person`'s list, `total` tall in a window `height` tall, is
    /// scrolled to: no further than its end.
    fn place(&self, person: &str, total: f32, height: f32) -> Scroll {
        let mut scroll = self
            .scroll
            .filter(|_| self.of.as_deref() == Some(person))
            .unwrap_or(Scroll::new(height));
        scroll.offset = scroll.offset.clamp(0.0, (total - scroll.height).max(0.0));
        scroll
    }
}

/// Where the tiles go: how many to a row, and each one's side, the room
/// shared among them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub columns: usize,
    pub side: f32,
}

impl Grid {
    pub fn new(room: f32) -> Self {
        // In a tiny window the one tile to a row is as wide as there's room.
        let room = room.max(LEAST / 2.0);
        let columns = (((room + GAP) / (LEAST + GAP)) as usize).clamp(1, ACROSS);
        let side = ((room + GAP) / columns as f32 - GAP).floor();
        Self { columns, side }
    }

    fn slots(self) -> Slots {
        Slots {
            columns: self.columns,
            step: Size::new(self.side + GAP, self.side + GAP),
            tile: Size::new(self.side, self.side),
            top: TOP,
        }
    }

    pub fn tile(self, index: usize) -> Rectangle {
        Rectangle::new(self.slots().at(index), Size::new(self.side, self.side))
    }

    pub fn height(self, count: usize) -> f32 {
        TOP + count.div_ceil(self.columns) as f32 * (self.side + GAP)
    }
}

/// The grid in the room the full profile leaves beside its card.
fn grid(ctx: Ctx<'_>) -> Grid {
    // The profile's own padding and the space between its two sides, then
    // the right one's padding.
    let around = 2.0 * 8.0 + 8.0 + 2.0 * 12.0;
    let width = super::full_width(ctx);
    Grid::new(width - super::full::side_width(width) - around - BAR)
}

/// A wishlist as it shows: this account's own in the order it was dragged
/// into here (`wishlist_order` in `layout.json`), as no documented route
/// gives Discord one; what was wished for since comes first, as Discord
/// lists it.
fn arranged<'a>(ctx: Ctx<'a>, person: &str, items: &'a [WishlistItem]) -> Vec<&'a WishlistItem> {
    let mut items: Vec<&WishlistItem> = items.iter().collect();
    let own = ctx.state.discord_user.as_deref() == Some(person);
    let Some(order) = ctx.layout.wishlist_order.get(person).filter(|_| own) else {
        return items;
    };
    let places: std::collections::HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(place, sku)| (sku.as_str(), place + 1))
        .collect();
    items.sort_by_key(|item| places.get(item.product.sku.as_str()).copied().unwrap_or(0));
    items
}

/// The items shown, by SKU, in their order.
#[cfg(test)]
pub fn skus(ctx: Ctx<'_>) -> Vec<String> {
    listed(ctx)
        .map(|(_, items)| items.iter().map(|item| item.product.sku.clone()).collect())
        .unwrap_or_default()
}

/// Puts this account's own item at `from` at `to`, and keeps the order.
pub fn reorder(app: &mut App, from: usize, to: usize) {
    app.pointed.wishlist.lifted = None;
    let ctx = app.ctx();
    let (person, mut order): (String, Vec<String>) = match listed(ctx) {
        Some((person, items)) if ctx.state.discord_user.as_deref() == Some(person) => {
            let items = items.iter().map(|item| item.product.sku.clone());
            (person.to_owned(), items.collect())
        }
        _ => return,
    };
    crate::widgets::sorted::moved(&mut order, from, to);
    app.layout.wishlist_order.insert(person, order);
    let orders = &app.layout.wishlist_order;
    crate::layout::store(app.client.root(), "wishlist_order", orders);
}

/// The wishlist on screen, with whose it is.
fn listed(ctx: Ctx<'_>) -> Option<(&str, Vec<&WishlistItem>)> {
    let shown = ctx
        .profiles
        .shown
        .as_ref()
        .filter(|shown| shown.look.view.large)?;
    let hidden = ctx.profiles.tab_for(&shown.look) != Tab::Wishlist
        || super::bump::standing(ctx, shown, ctx.profiles.revealed.as_ref()).is_some();
    let profile = shown.look.profile();
    match &profile.wishlist {
        Wishlist::Loaded(items) if !hidden => {
            Some((profile.id.as_str(), arranged(ctx, &profile.id, items)))
        }
        _ => None,
    }
}

/// The stills a tile draws.
fn stills(product: &ShopProduct) -> Vec<String> {
    match product.kind {
        ShopKind::Frame => product
            .items
            .iter()
            .take(1)
            .flat_map(|item| &item.frame)
            .map(|layer| layer.src.clone())
            .collect(),
        ShopKind::Bundle if parts(product).len() > 1 => {
            parts(product).into_iter().map(str::to_owned).collect()
        }
        _ => product
            .preview_picture()
            .map(str::to_owned)
            .into_iter()
            .collect(),
    }
}

/// A bundle's parts that have a picture, four at most.
fn parts(product: &ShopProduct) -> Vec<&str> {
    product
        .items
        .iter()
        .filter_map(|item| item.picture.as_deref())
        .take(4)
        .collect()
}

/// Asks for the pictures of the tiles in view and near, and keeps the clocks
/// of the effects in view: after anything that may have moved or changed
/// them. Nothing while no wishlist shows.
pub fn follow(app: &mut App) -> Task<Message> {
    let found = {
        let ctx = app.ctx();
        listed(ctx).map(|(person, items)| {
            let prefs = &ctx.layout.prefs;
            // With pictures that never play, their moving versions aren't
            // asked for.
            let play = prefs.reduce_motion != Some(true)
                && matches!(
                    prefs.animate,
                    crate::layout::Animate::Focused | crate::layout::Animate::Always
                );
            let grid = grid(ctx);
            let scroll = ctx.pointed.wishlist.place(
                person,
                grid.height(items.len()),
                ctx.look.window.height,
            );
            let end = scroll.offset + scroll.height;
            let (mut playing, mut pictures, mut later) = (Vec::new(), Vec::new(), Vec::new());
            for (index, item) in items.iter().enumerate() {
                let at = grid.tile(index);
                let bottom = at.y + at.height;
                let product = &item.product;
                if bottom > scroll.offset && at.y < end {
                    pictures.extend(stills(product));
                    let plays = play
                        && match product.kind {
                            ShopKind::Decoration | ShopKind::Nameplate => {
                                ctx.state.cosmetics.moving
                            }
                            ShopKind::Effect => true,
                            _ => false,
                        };
                    if plays {
                        pictures.extend(product.moving_pictures());
                        playing.push(product.sku.clone());
                    }
                } else if bottom > scroll.offset - MARGIN && at.y < end + MARGIN {
                    later.extend(stills(product));
                }
            }
            pictures.extend(later);
            (person.to_owned(), playing, pictures)
        })
    };
    let (of, playing, pictures) = match found {
        Some((person, playing, pictures)) => (Some(person), playing, pictures),
        None => (None, Vec::new(), Vec::new()),
    };
    let mut tasks = Vec::new();
    let shelf = &mut app.pointed.wishlist;
    if shelf.of != of {
        // Another person's starts from its top.
        if shelf.of.is_some() && of.is_some() {
            tasks.push(iced::widget::operation::scroll_to(
                LIST,
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(0.0),
                },
            ));
        }
        shelf.scroll = None;
        shelf.lifted = None;
        shelf.of = of;
    }
    if shelf.pictures != pictures {
        shelf.pictures.clone_from(&pictures);
        app.client
            .dispatch(Action::Shop(ShopInput::Wished(pictures)));
        // Asked here: this runs last, and a still pointer brings no other
        // message to ask after it.
        tasks.push(app.ask());
    }
    let plays = crate::pictures::plays(app);
    tasks.push(crate::shop::sync_tiles(
        &mut app.pointed.shop_effect,
        app.client.state(),
        &playing,
        plays,
    ));
    Task::batch(tasks)
}

/// The profile closes and the Shop opens, on the product `sku` when there's
/// one.
pub fn open_shop(app: &mut App, sku: Option<String>) -> Task<Message> {
    let closed = app.profile_event(Event::Close);
    match sku {
        Some(sku) => app.client.dispatch(Action::Shop(ShopInput::Open(sku))),
        None => {
            app.client
                .dispatch(Action::Navigate(Navigation::DirectMessages));
            app.client.dispatch(Action::OpenDmScreen(DmScreen::Shop));
        }
    }
    closed
}

/// This account's own full profile, on its wishlist: from the Shop.
pub fn open_own(app: &mut App) -> Task<Message> {
    if let Some(user) = app.client.state().discord_user.clone() {
        app.profiles.tab = Some(Tab::Wishlist);
        app.client
            .dispatch(Action::ShowProfile { user, large: true });
    }
    app.sync()
}

/// The tab's page.
pub(super) fn page<'a>(ctx: Ctx<'a>, shown: &'a Shown, inks: &Inks) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let theme = ctx.look.theme;
    let retry = |event: Message| -> Element<'a, Message> {
        action(theme, tr("Try Again"), Kind::Plain, Some(event)).into()
    };
    let items = match &profile.wishlist {
        Wishlist::Loaded(items) if !items.is_empty() => items,
        Wishlist::Loaded(_) => {
            let words = if look.own {
                tr("Nothing on your wishlist yet.")
            } else {
                tr("Nothing on their wishlist.")
            };
            return said(inks, words, Some(browse(ctx)));
        }
        Wishlist::Hidden => return said(inks, tr("This wishlist is private."), None),
        Wishlist::Failed => {
            let again = retry(Message::Profile(Event::WishlistRetry));
            return said(inks, tr("Couldn't load the wishlist."), Some(again));
        }
        // The profile that says where it is didn't come.
        Wishlist::Unasked if !look.view.loading && look.view.note.is_some() => {
            let again = retry(Message::Profile(Event::Retry(false)));
            return said(inks, tr("Couldn't load the wishlist."), Some(again));
        }
        Wishlist::Unasked | Wishlist::Loading => return coming(ctx),
    };
    // As the Shop's: their frames stay to play again while it shows.
    let _thrifty = ctx.pictures.players.thrifty(crate::shop::FRAME_GAP);
    let count = if items.len() == 1 {
        tr("1 Item").to_owned()
    } else {
        t(format!("{} Items", items.len()))
    };
    let head = row![
        text(count).size(12).font(SEMIBOLD).color(inks.ink2),
        Space::new().width(Length::Fill),
        browse(ctx),
    ]
    .align_y(Alignment::Center)
    .padding(Padding::ZERO.right(BAR));
    let mut page = column![head].spacing(8).height(Length::Fill);
    if look.own
        && profile
            .wishlist_place
            .as_ref()
            .is_some_and(|place| place.private)
    {
        page = page.push(
            text(tr("Your wishlist is private: only you can see it."))
                .size(12)
                .color(inks.ink3),
        );
    }
    let items = arranged(ctx, &profile.id, items);
    let grid = grid(ctx);
    let total = grid.height(items.len());
    let scroll = ctx
        .pointed
        .wishlist
        .place(&profile.id, total, ctx.look.window.height);
    let carried = ctx.pointed.wishlist.lifted;
    let mut rows = Sorted::new(grid.slots(), items.len());
    // On one's own, the items drag into another order.
    if ctx.state.discord_user.as_deref() == Some(profile.id.as_str()) {
        rows = rows
            .on_move(items.len(), |from, to| {
                Message::Profile(Event::WishMoved(from, to))
            })
            .on_lift(|place| Message::Profile(Event::WishLifted(place)));
    }
    for (index, item) in items.into_iter().enumerate() {
        let at = grid.tile(index);
        if carried == Some(index) {
            // Built wherever its place is.
        } else if at.y + at.height < scroll.offset - MARGIN
            || at.y > scroll.offset + scroll.height + MARGIN
        {
            continue;
        }
        rows.push(
            crate::app::key(&item.product.sku),
            index,
            tile(ctx, item, grid.side, inks, look.own),
        );
    }
    let rows = container(rows).padding(Padding::ZERO.bottom(GAP));
    let list = crate::widgets::Settle::new(
        scroll_view(rows)
            .id(iced::widget::Id::new(LIST))
            .on_scroll(|viewport| Message::Profile(Event::WishlistScrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::Profile(Event::WishlistScrolled(viewport)) => Some(viewport),
            _ => None,
        },
    );
    page.push(backcord_iced_kit::widgets::marquee::edge_scroll(
        list,
        carried.is_some(),
    ))
    .into()
}

/// Browse the Shop.
fn browse<'a>(ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    action(
        theme,
        tr("Browse the Shop"),
        Kind::Plain,
        Some(Message::Profile(Event::OpenShop(None))),
    )
    .icon(ctx.look.icon(Icon::Shop, 16, rgb(theme.text)))
    .small()
    .into()
}

/// What there is to say in place of the tiles, and what to do about it.
fn said<'a>(
    inks: &Inks,
    words: &'a str,
    button: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut lines = column![
        text(words)
            .size(14)
            .color(inks.ink2)
            .align_x(Alignment::Center)
    ]
    .spacing(12)
    .align_x(Alignment::Center);
    if let Some(button) = button {
        lines = lines.push(button);
    }
    container(lines)
        .padding([0, 32])
        .center(Length::Fill)
        .into()
}

/// The tiles' shapes, while Discord is asked.
fn coming<'a>(ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let grid = grid(ctx);
    let mut lines = column![bone(theme, 72.0, 14.0, 7.0)].spacing(GAP);
    for _ in 0..3 {
        let mut line = row![].spacing(GAP);
        for _ in 0..grid.columns {
            line = line.push(bone(theme, grid.side, grid.side, RADIUS));
        }
        lines = lines.push(line);
    }
    container(lines)
        .padding(Padding::ZERO.top(8.0))
        .height(Length::Fill)
        .clip(true)
        .into()
}

/// An item's tile: its preview, a tick when it's owned, and its name and
/// price under the pointer.
fn tile<'a>(
    ctx: Ctx<'a>,
    item: &'a WishlistItem,
    side: f32,
    inks: &Inks,
    own: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let product = &item.product;
    let catalog = ctx.state.shop.catalog.value.as_ref();
    let owned = item.owned || (own && catalog.is_some_and(|catalog| catalog.owns(product)));
    let price = if owned {
        Some(tr("Owned").to_owned())
    } else {
        catalog.and_then(|catalog| {
            let (_, sold) = catalog.product(&product.sku)?;
            Some(crate::shop::price_words(
                catalog,
                sold,
                crate::shop::nitro(ctx),
            ))
        })
    };
    let mut face = stack![
        container(art(ctx, product, side, inks))
            .center(side)
            .clip(true)
    ];
    if owned {
        let tick = ctx
            .look
            .glyph(Icon::CircleCheckFilled, 18, crate::style::good(theme));
        face = face.push(placed(tick, side - 18.0 - 6.0, 6.0));
    }
    let open = Message::Profile(Event::OpenShop(Some(product.sku.clone())));
    let hover = inks.hover;
    let face = button(face)
        .width(side)
        .height(side)
        .padding(0)
        .on_press(open.clone())
        .style(move |_, status| {
            let mut style = button::Style::default();
            if controls::lights(status) {
                style = style.with_background(hover);
            }
            style.border = iced::Border::default().rounded(RADIUS);
            style
        });
    let ground = inks.tile;
    let card = container(key_button(
        product.name.as_str(),
        theme.accent,
        RADIUS,
        Some(open),
        face,
    ))
    .style(move |_| rounded(ground, RADIUS));
    let mut words = column![
        text(product.name.as_str())
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(2);
    if let Some(price) = price {
        words = words.push(text(price).size(12).color(theme.secondary));
    }
    iced::widget::tooltip(
        Wrap::new(card, Lift),
        container(words)
            .padding([7, 10])
            .max_width(240)
            .style(controls::tip_style(theme)),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// What a product is, on nobody, in a tile `side` across; the Shop's glyph
/// while there's no picture of it.
fn art<'a>(ctx: Ctx<'a>, product: &'a ShopProduct, side: f32, inks: &Inks) -> Element<'a, Message> {
    let glyph =
        || -> Element<'a, Message> { ctx.look.glyph(Icon::Shop, 32, ctx.look.theme.faint).into() };
    let blank = faded(inks.ink3, 0.35);
    match (product.kind, product.preview_picture()) {
        (ShopKind::Decoration, Some(url)) => decoration(ctx, url, side, blank),
        (ShopKind::Nameplate, Some(url)) => plate(ctx, url, side, blank),
        (ShopKind::Effect, Some(url)) => {
            let Some((still, size)) = crate::shop::still(ctx, url, (side * 0.86).round()) else {
                return glyph();
            };
            let since = ctx.pointed.shop_effect.tile_since(&product.sku);
            stack![
                blank_card(size, blank),
                crate::shop::effect_preview(ctx, product, still, size, since)
            ]
            .into()
        }
        (ShopKind::Frame, _) if !product.items.is_empty() => {
            super::cosmetic::frame_thumbnail(ctx, &product.items[0].frame, Size::new(side, side))
        }
        (ShopKind::Bundle, _) if parts(product).len() > 1 => {
            let parts = parts(product);
            let drawn: Vec<_> = leaning(parts.len())
                .iter()
                .zip(parts)
                .filter_map(|(&(x, y, part, degrees), url)| {
                    let (handle, size) = crate::shop::still(ctx, url, (side * part).round())?;
                    let corner =
                        Point::new(side * x - size.width / 2.0, side * y - size.height / 2.0);
                    Some((handle, Rectangle::new(corner, size), degrees))
                })
                .collect();
            if drawn.is_empty() {
                return glyph();
            }
            Element::new(Tilted { side, parts: drawn })
        }
        (_, Some(url)) => match crate::shop::still(ctx, url, (side * 0.8).round()) {
            Some((still, size)) => Pic::new(still, size).into(),
            None => glyph(),
        },
        (_, None) => glyph(),
    }
}

/// A decoration round a blank avatar.
fn decoration<'a>(ctx: Ctx<'a>, url: &str, side: f32, blank: Color) -> Element<'a, Message> {
    let disc = (side * 0.54).round();
    // As much larger than its avatar as everywhere else.
    let around = (disc * 1.2).round();
    let square = Size::new(around, around);
    let person = ctx
        .look
        .glyph(Icon::User, (disc * 0.56) as u32, ctx.look.theme.secondary);
    let avatar = container(person)
        .center(disc)
        .style(move |_| rounded(blank, disc / 2.0));
    let still = ctx.sharp_picture(url, around as u32, false);
    let moving = ctx
        .state
        .cosmetics
        .moving
        .then(|| {
            let at = Rectangle::with_size(square);
            ctx.moving(&crate::looks::animated_url(url), square, at, false)
        })
        .flatten();
    let worn: Element<'a, Message> = match (moving, still) {
        (Some(moving), still) => moving.forever().still(still).into(),
        (None, Some(still)) => Pic::new(still, square).into(),
        (None, None) => Space::new().into(),
    };
    stack![container(avatar).center(around), worn].into()
}

/// A nameplate on the middle one of five blank members.
fn plate<'a>(ctx: Ctx<'a>, url: &str, side: f32, blank: Color) -> Element<'a, Message> {
    let height = (side / 5.5).floor();
    let width = side - 12.0;
    let disc = (height * 0.62).round();
    let mut list = column![];
    for (index, bar) in [0.5, 0.36, 0.44, 0.3, 0.4].into_iter().enumerate() {
        let member = row![
            container(Space::new())
                .width(disc)
                .height(disc)
                .style(move |_| rounded(blank, disc / 2.0)),
            container(Space::new())
                .width((side * bar).round())
                .height((height * 0.3).round())
                .style(move |_| rounded(blank, height * 0.15)),
        ]
        .spacing(6)
        .padding([0, 6])
        .width(width)
        .height(height)
        .align_y(Alignment::Center);
        let member: Element<'a, Message> = if index == 2 {
            let strip = crate::members::plate_picture(ctx, url, height, 4.0, 1.0, true);
            let ground = ctx.look.theme.raised;
            PlateRow::new(member, strip, None, ground, 0.0, 1.0)
                .account()
                .into()
        } else {
            member.into()
        };
        list = list.push(container(member).width(width).clip(true));
    }
    list.into()
}

/// A profile card nobody's, `size` big: a banner, an avatar and three lines.
fn blank_card<'a>(size: Size, blank: Color) -> Element<'a, Message> {
    let bar = move |width: f32, height: f32, radius: f32| {
        container(Space::new())
            .width((size.width * width).round())
            .height(height)
            .style(move |_| rounded(blank, radius))
    };
    let disc = (size.width * 0.3).round();
    container(
        column![
            bar(1.0, (size.height * 0.24).round(), 4.0),
            column![
                container(Space::new())
                    .width(disc)
                    .height(disc)
                    .style(move |_| rounded(blank, disc / 2.0)),
                bar(0.6, 5.0, 2.5),
                bar(0.8, 4.0, 2.0),
                bar(0.5, 4.0, 2.0),
            ]
            .spacing(5)
            .padding([0, 5]),
        ]
        .spacing(5),
    )
    .width(size.width)
    .height(size.height)
    .clip(true)
    .into()
}

/// Where each of a bundle's `count` parts goes in its tile: its middle and
/// its longer side, as shares of the tile's, and how it leans, in degrees.
fn leaning(count: usize) -> &'static [(f32, f32, f32, f32)] {
    match count {
        2 => &[(0.37, 0.4, 0.58, -9.0), (0.63, 0.6, 0.58, 8.0)],
        3 => &[
            (0.33, 0.35, 0.5, -10.0),
            (0.67, 0.38, 0.5, 9.0),
            (0.5, 0.69, 0.5, -4.0),
        ],
        _ => &[
            (0.32, 0.32, 0.44, -9.0),
            (0.68, 0.34, 0.44, 7.0),
            (0.33, 0.68, 0.44, 6.0),
            (0.68, 0.69, 0.44, -8.0),
        ],
    }
}

/// Pictures leaning together in a square, each in its place.
struct Tilted {
    side: f32,
    parts: Vec<(Handle, Rectangle, f32)>,
}

impl<M> Widget<M, Theme, Renderer> for Tilted {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.side), Length::Fixed(self.side))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(Size::new(self.side, self.side))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::image::Renderer as _;
        let bounds = layout.bounds();
        for (handle, at, degrees) in &self.parts {
            renderer.draw_image(
                Image {
                    handle: handle.clone(),
                    filter_method: FilterMethod::Linear,
                    rotation: Radians(degrees.to_radians()),
                    border_radius: 0.0.into(),
                    opacity: 1.0,
                    // Leaning, it has no pixels to line up with.
                    snap: false,
                },
                *at + Vector::new(bounds.x, bounds.y),
                bounds,
            );
        }
    }
}

/// A tile rising a little under the pointer and settling back as it leaves,
/// from wherever it is; still without Phoenix animations, or with Reduce
/// Motion ([`motion::Kind::Hover`]). Where the pointer finds it is its place
/// all along.
struct Lift;

#[derive(Default)]
struct Raised {
    up: bool,
    from: f32,
    since: Option<Instant>,
}

impl Raised {
    fn lasts(&self) -> std::time::Duration {
        let timing = motion::Kind::Hover.timing();
        if self.up { timing.open } else { timing.close }
    }

    /// The pointer came onto it or left: it moves from where it is.
    fn point(&mut self, up: bool, now: Instant) -> bool {
        if up == self.up {
            return false;
        }
        self.from = self.at(now);
        self.up = up;
        self.since = Some(now);
        true
    }

    /// How far up it is at `now`, from 0 to 1.
    fn at(&self, now: Instant) -> f32 {
        let to = if self.up { 1.0 } else { 0.0 };
        self.since.map_or(to, |since| {
            self.from + (to - self.from) * motion::shown(since, now, self.lasts())
        })
    }

    fn moves(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| now.saturating_duration_since(since) < self.lasts())
    }
}

impl<M> Hooks<M> for Lift {
    type State = Raised;

    fn update(
        &mut self,
        state: &mut Raised,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let drawn = match event {
            iced::Event::Window(window::Event::RedrawRequested(now)) => {
                Some(motion::frame_time(*now))
            }
            _ => None,
        };
        let now = drawn.unwrap_or_else(motion::moment);
        if state.point(at.cursor.is_over(at.bounds), now) || (drawn.is_some() && state.moves(now)) {
            shell.request_redraw();
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Raised,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        use iced::advanced::Renderer as _;
        let up = state.at(motion::draw_time());
        // Without the time to rise in, it stays where it is.
        if up <= 0.0 || motion::Kind::Hover.timing().open.is_zero() {
            child(renderer);
        } else {
            renderer.with_translation(Vector::new(0.0, -LIFT * up), |renderer| child(renderer));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn three_tiles_share_the_room_and_fewer_a_narrow_one() {
        // The full profile at its widest, and at its narrowest.
        assert_eq!(
            Grid::new(564.0),
            Grid {
                columns: 3,
                side: 177.0
            }
        );
        assert_eq!(Grid::new(324.0).columns, 3);
        assert_eq!(Grid::new(220.0).columns, 2);
        assert_eq!(Grid::new(10.0).columns, 1);
        // A tiny window's tile stays inside the room it has.
        assert_eq!(Grid::new(80.0).side, 80.0);
        let grid = Grid::new(428.0);
        assert_eq!(grid.side, 132.0);
        assert_eq!(grid.tile(4).position(), Point::new(148.0, TOP + 148.0));
        assert_eq!(grid.height(4), TOP + 2.0 * 148.0);
        assert_eq!(grid.height(0), TOP);
    }

    #[test]
    fn a_shorter_list_or_another_persons_starts_inside_it() {
        let shelf = Shelf {
            of: Some("1".into()),
            scroll: Some(Scroll {
                offset: 900.0,
                height: 400.0,
            }),
            ..Default::default()
        };
        assert_eq!(shelf.place("1", 2000.0, 700.0).offset, 900.0);
        assert_eq!(shelf.place("1", 1000.0, 700.0).offset, 600.0);
        assert_eq!(shelf.place("2", 2000.0, 700.0).offset, 0.0);
    }

    #[test]
    fn a_tile_turns_back_from_where_it_is_and_stays_with_reduce_motion() {
        let (phoenix, still) = (motion::phoenix(), motion::reduce_motion());
        motion::set_reduce_motion(false);
        motion::set_phoenix(true);
        let start = Instant::now();
        let mut tile = Raised::default();
        assert!(!tile.moves(start), "at rest it asks for no frame");
        assert!(tile.point(true, start));
        assert!(!tile.point(true, start), "once as the pointer comes");
        let half = start + motion::Kind::Hover.timing().open / 2;
        let up = tile.at(half);
        assert!(up > 0.0 && up < 1.0);
        assert!(tile.moves(half));
        tile.point(false, half);
        assert_eq!(tile.at(half), up, "from where it is");
        let end = half + Duration::from_secs(1);
        assert_eq!(tile.at(end), 0.0);
        assert!(!tile.moves(end), "and it asks for no more frames");
        motion::set_reduce_motion(true);
        tile.point(true, end);
        assert!(!tile.moves(end));
        motion::set_reduce_motion(still);
        motion::set_phoenix(phoenix);
    }
}
