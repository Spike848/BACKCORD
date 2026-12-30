//! The choice of a collectible for the main profile, as Discord's client
//! lays it out: the avatar decorations, profile effects, nameplates or
//! profile frames this account owns and the shop's in a list, and beside it
//! the profile wearing the one chosen. A nameplate shows on a member's row,
//! a decoration alone, an effect or a frame on a little card; a nameplate
//! and a decoration play under the pointer, and what the preview wears plays
//! always, but for frames, whose layers are stills. Apply asks before Discord
//! is told; one of the shop's opens in BACKCORD's own Shop.

use std::collections::HashSet;

use backcord_core::chat::{Collectible, CollectibleKind, Presence, Wardrobe};
use iced::{
    Alignment, Color, Element, Length, Point, Rectangle, Size,
    widget::{Space, button, column, container, mouse_area, opaque, row, stack, text},
};

use crate::{
    app::Message,
    controls::{self, Kind, action, lights, placed},
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    looks,
    pictures::{Face, Icon, Mark},
    profile::{Mode, Shown},
    style::{faded, rounded},
    theme::rgb,
    widgets::{
        Pic, PlateRow,
        press::{self, Role},
        scroll_view,
    },
};

use super::{Editor, Event, message};

const HEIGHT: f32 = 680.0;
const ROOM: f32 = 32.0;
const PAD: f32 = 20.0;
/// Between the list, the room at its right, and the preview's column.
const GAP: f32 = 16.0;
const PREVIEW: f32 = 280.0;
/// A nameplate's row: a member's in Discord's list.
const PLATE: Size = Size::new(224.0, 42.0);
/// A tile of the other kinds, three to a row, and the room between two.
const TILE: Size = Size::new(83.0, 80.0);
const SPACING: f32 = 12.0;
/// The shop's items shown at first, and how many more each Show More adds:
/// a frame's pictures are large, so they come a page at a time.
pub(super) const SHOP_PAGE: usize = 48;
/// The search's field, and how many items there are before it shows.
const SEARCH: &str = "wardrobe-search";
const SEARCHED_FROM: usize = 9;

/// The window's title for a kind.
fn title(kind: CollectibleKind) -> &'static str {
    backcord_iced_kit::i18n::tr(match kind {
        CollectibleKind::Decoration => "Change Avatar Decoration",
        CollectibleKind::Effect => "Change Profile Effect",
        CollectibleKind::Nameplate => "Change Nameplate",
        CollectibleKind::Frame => "Change Profile Frame",
    })
}

/// What the confirmation calls a kind.
fn kind_name(kind: CollectibleKind) -> &'static str {
    backcord_iced_kit::i18n::tr(match kind {
        CollectibleKind::Decoration => "Avatar Decoration",
        CollectibleKind::Effect => "Profile Effect",
        CollectibleKind::Nameplate => "Nameplate",
        CollectibleKind::Frame => "Profile Frame",
    })
}

/// The heading over those owned.
fn owned_title(kind: CollectibleKind) -> &'static str {
    match kind {
        CollectibleKind::Decoration => "Your Decorations",
        CollectibleKind::Effect => "Your Effects",
        CollectibleKind::Nameplate => "Your Nameplates",
        CollectibleKind::Frame => "Your Frames",
    }
}

/// The items of a kind whose names have `query`, owned and the first
/// `shown` of the shop's not owned, and how many the shop has of them.
fn items<'a>(
    wardrobe: &'a Wardrobe,
    kind: CollectibleKind,
    shown: usize,
    query: &str,
) -> (Vec<&'a Collectible>, Vec<&'a Collectible>, usize) {
    let Wardrobe::Loaded { owned, shop } = wardrobe else {
        return (Vec::new(), Vec::new(), 0);
    };
    let owned: Vec<&Collectible> = owned.iter().filter(|item| item.kind == kind).collect();
    // The shop has hundreds, and every view asks: each looked for once, not
    // compared with all that's owned.
    let mine: HashSet<&str> = owned.iter().map(|item| item.sku.as_str()).collect();
    let query = query.trim().to_lowercase();
    let named =
        |item: &Collectible| query.is_empty() || item.name.to_lowercase().contains(query.as_str());
    let sold: Vec<&Collectible> = shop
        .iter()
        .filter(|item| item.kind == kind && named(item))
        .filter(|item| !mine.contains(item.sku.as_str()))
        .collect();
    let total = sold.len();
    let owned = owned.into_iter().filter(|item| named(item)).collect();
    (owned, sold.into_iter().take(shown).collect(), total)
}

/// An effect's picture on its tile: its still as the Shop previews it, a
/// tile's width across, else the shop's own.
fn effect_still(item: &Collectible) -> Option<&str> {
    let effect = item.effect.as_ref();
    effect
        .and_then(|effect| effect.still.as_deref())
        .or(item.picture.as_deref())
}

/// The pictures the open choice shows, with the moving ones of what's
/// pointed at and of what the preview wears.
pub(super) fn pictures(
    ctx: crate::ctx::Ctx<'_>,
    editor: &Editor,
    kind: CollectibleKind,
) -> Vec<String> {
    let Some(core) = ctx.state.profile_editor.as_ref() else {
        return Vec::new();
    };
    let chosen = core.chosen.as_ref().and_then(|(_, sku)| sku.as_deref());
    let plays = |item: &Collectible| {
        ctx.state.cosmetics.moving
            && [editor.pointed.as_deref(), chosen].contains(&Some(item.sku.as_str()))
    };
    let (owned, shop, _) = items(
        &core.wardrobe,
        kind,
        editor.shop_shown,
        &editor.wardrobe_query,
    );
    let mut urls = Vec::new();
    for item in owned.into_iter().chain(shop) {
        match kind {
            // A frame is drawn whole, from its layers.
            CollectibleKind::Frame => {
                urls.extend(item.frame.iter().map(|layer| layer.src.clone()));
            }
            CollectibleKind::Effect => urls.extend(effect_still(item).map(str::to_owned)),
            CollectibleKind::Decoration | CollectibleKind::Nameplate => {
                urls.extend(item.picture.clone());
                if plays(item) {
                    urls.extend(item.picture.as_deref().map(looks::animated_url));
                }
            }
        }
    }
    // What the account wears, which the preview shows until another is
    // chosen.
    if kind == CollectibleKind::Nameplate
        && let Some(plate) = &ctx.state.account_nameplate
    {
        urls.push(plate.picture.to_string());
        if ctx.state.cosmetics.moving {
            urls.push(looks::animated_url(&plate.picture));
        }
    }
    urls
}

/// A tile `size` big: lit under the pointer, ringed in the accent when
/// `picked`, over its picture, and with a lock on one of the shop's.
fn tile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    (words, role): (&str, Role),
    face: Element<'a, Message>,
    size: Size,
    locked: bool,
    press: Message,
) -> Element<'a, Message> {
    const RADIUS: f32 = 8.0;
    let theme = ctx.look.theme;
    let (ground, hover, accent) = (theme.raised, theme.hover, theme.accent);
    let mut layers = stack![
        press::press(words, role, theme.text, Some(press.clone()),)
            .round(RADIUS, -1.0)
            .wrap(
                button(container(face).center(Length::Fill).clip(true))
                    .padding(0)
                    .width(size.width)
                    .height(size.height)
                    .clip(true)
                    .on_press(press)
                    .style(move |_, status| {
                        let fill = if lights(status) { hover } else { ground };
                        let mut style = button::Style::default().with_background(fill);
                        style.border = crate::style::round(RADIUS);
                        style
                    }),
            )
    ];
    if locked {
        let lock = ctx
            .look
            .glyph(Icon::Lock, 12, Color::WHITE)
            .boxed(20)
            .style(|_| rounded(faded(Color::BLACK, 0.6), 10));
        layers = layers.push(placed(lock, size.width - 24.0, 4.0));
    }
    if role == (Role::Option { chosen: true }) {
        layers = layers.push(
            container(Space::new())
                .width(size.width)
                .height(size.height)
                .style(move |_| container::Style {
                    border: iced::Border {
                        color: accent,
                        width: 2.0,
                        radius: RADIUS.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    layers.into()
}

/// None's and Shop's tiles: an icon over its word.
fn word_tile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    word: &'static str,
    kind: CollectibleKind,
    role: Role,
    press: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face = column![
        ctx.look.glyph(icon, 24, theme.text),
        text(backcord_iced_kit::i18n::tr(word))
            .size(12)
            .color(theme.text)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(4)
    .align_x(Alignment::Center);
    // Side by side over the nameplates' rows.
    let size = if kind == CollectibleKind::Nameplate {
        Size::new((PLATE.width - SPACING) / 2.0, TILE.height)
    } else {
        TILE
    };
    let words = backcord_iced_kit::i18n::tr(word);
    tile(ctx, (words, role), face.into(), size, false, press)
}

/// A member nobody is, as Discord's rows of nameplates show one: a blank
/// avatar, online, and a bar for the name.
fn nobody<'a>(ctx: crate::ctx::Ctx<'a>, ground: Color, bar: Length) -> Element<'a, Message> {
    let ink = faded(ctx.look.theme.muted, 0.5);
    let mut avatar = stack![
        container(Space::new())
            .width(32)
            .height(32)
            .style(move |_| rounded(ink, 16))
    ];
    if let Some(dot) = ctx.mark(Mark::Dot(Presence::Online, rgb(ground))) {
        avatar = avatar.push(placed(Pic::square(dot, 16.0), 20.0, 20.0));
    }
    row![
        // The dot reaches past the avatar's corner.
        avatar.width(36).height(36),
        container(Space::new())
            .width(bar)
            .height(14)
            .style(move |_| rounded(ink, 8)),
    ]
    .spacing(8)
    .padding(iced::Padding {
        left: 8.0,
        right: 32.0,
        ..iced::Padding::ZERO
    })
    .align_y(Alignment::Center)
    .into()
}

/// What an item's tile shows; `pointed` plays it.
fn picture<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &'a Collectible,
    pointed: bool,
) -> Element<'a, Message> {
    let url = item.picture.as_deref();
    match item.kind {
        CollectibleKind::Nameplate => {
            let strength = if pointed { 1.0 } else { 0.8 };
            let plate = url.and_then(|url| {
                crate::members::plate_picture(ctx, url, PLATE.height, 8.0, strength, pointed)
            });
            let ground = ctx.look.theme.raised;
            let member = container(nobody(ctx, ground, Length::Fill)).center_y(PLATE.height);
            PlateRow::new(member, plate, None, ground, 0.0, 1.0)
                .account()
                .into()
        }
        CollectibleKind::Decoration => {
            const SIDE: f32 = 64.0;
            let square = Size::new(SIDE, SIDE);
            let still = url.and_then(|url| ctx.sharp_picture(url, SIDE as u32, false));
            let moving = url
                .filter(|_| pointed && ctx.state.cosmetics.moving)
                .and_then(|url| {
                    let at = Rectangle::with_size(square);
                    ctx.moving(&looks::animated_url(url), square, at, false)
                });
            match (moving, still) {
                (Some(moving), still) => moving.forever().still(still).into(),
                (None, Some(still)) => Pic::new(still, square).into(),
                (None, None) => Space::new().into(),
            }
        }
        CollectibleKind::Effect => {
            crate::profile::cosmetic::effect_thumbnail(ctx, effect_still(item), TILE)
        }
        CollectibleKind::Frame => crate::profile::cosmetic::frame_thumbnail(ctx, &item.frame, TILE),
    }
}

/// The item chosen of a kind, from what's loaded.
fn chosen_item<'a>(wardrobe: &'a Wardrobe, sku: &str) -> Option<&'a Collectible> {
    let Wardrobe::Loaded { owned, shop } = wardrobe else {
        return None;
    };
    owned.iter().chain(shop).find(|item| item.sku == sku)
}

/// The preview: the account wearing what's chosen, in `height` at most.
fn preview<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    kind: CollectibleKind,
    plate: Option<&'a str>,
    height: f32,
) -> Element<'a, Message> {
    let sunken = ctx.look.theme.sunken;
    match kind {
        CollectibleKind::Nameplate => container(plate_preview(ctx, shown, plate))
            .width(PREVIEW)
            .padding([0.0, (PREVIEW - PLATE.width) / 2.0])
            .style(move |_| rounded(sunken, 8))
            .into(),
        CollectibleKind::Decoration => decoration_preview(ctx, shown),
        CollectibleKind::Effect | CollectibleKind::Frame => {
            // Room for a frame past the card's sides, top and foot.
            let framed = kind == CollectibleKind::Frame || !shown.look.profile().frame.is_empty();
            let side = if framed { GAP } else { 0.0 };
            let width = PREVIEW - 2.0 * side;
            let above = crate::profile::cosmetic::frame_room_above(ctx, shown, Mode::Card, width);
            let ends = above.ceil().max(side);
            container(profile_preview(ctx, shown, width))
                .padding([ends, side])
                .width(PREVIEW)
                .height(height)
                .into()
        }
    }
}

/// The account's row wearing the nameplate among others', as in a member
/// list, cut at its top and foot.
fn plate_preview<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    plate: Option<&'a str>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let profile = shown.look.profile();
    let other = |height: f32| {
        container(nobody(ctx, theme.sunken, Length::Fixed(124.0)))
            .center_y(height)
            .clip(true)
    };
    let presence = shown.look.presence.unwrap_or(Presence::Online);
    let face = row![
        ctx.face(Face {
            dot: Some((presence, rgb(theme.raised), Point::new(20.0, 20.0))),
            ..shown.face(32.0)
        }),
        elide(profile.name.as_str())
            .size(16)
            .font(MEDIUM)
            .color(theme.text),
    ]
    .spacing(12)
    .padding([0, 8])
    .height(PLATE.height)
    .align_y(Alignment::Center);
    let strip =
        plate.and_then(|url| crate::members::plate_picture(ctx, url, PLATE.height, 8.0, 1.0, true));
    let raised = theme.raised;
    let own = container(PlateRow::new(face, strip, None, raised, 0.0, 1.0).account())
        .width(PLATE.width)
        .clip(true)
        .style(move |_| rounded(raised, 8));
    // Discord's box is 190 px high round five such rows.
    const CUT: f32 = (190.0 - 3.0 * PLATE.height) / 2.0;
    column![
        other(CUT),
        other(PLATE.height),
        own,
        other(PLATE.height),
        other(CUT)
    ]
    .into()
}

/// The avatar in its decoration, large, and beside it as small as the rest
/// of the client draws it.
fn decoration_preview<'a>(ctx: crate::ctx::Ctx<'a>, shown: &'a Shown) -> Element<'a, Message> {
    const BOX: f32 = 208.0;
    let sunken = ctx.look.theme.sunken;
    let profile = shown.look.profile();
    let decoration = ctx
        .state
        .cosmetics
        .decoration(profile.decoration.as_deref());
    let large = crate::profile::body::profile_avatar(
        ctx,
        shown,
        152.0,
        true,
        Color::TRANSPARENT,
        Mode::Card,
    );
    let presence = shown.look.presence.unwrap_or(Presence::Online);
    let small = |size: f32, dot: bool| {
        let corner = Point::new(size - 12.0, size - 12.0);
        ctx.face(Face {
            decoration,
            play: true,
            dot: dot.then(|| (presence, rgb(sunken), corner)),
            ..shown.face(size)
        })
    };
    let ground = move |_: &iced::Theme| rounded(sunken, 8);
    row![
        container(large).center(BOX).style(ground),
        container(
            column![
                small(40.0, false),
                small(32.0, false),
                small(40.0, true),
                small(32.0, true),
            ]
            .spacing(16)
            .align_x(Alignment::Center),
        )
        .center_x(PREVIEW - BOX - SPACING)
        .center_y(BOX)
        .style(ground),
    ]
    .spacing(SPACING)
    .into()
}

/// The account's whole card in its effect, playing, and its frame, only to
/// look at.
fn profile_preview<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    width: f32,
) -> Element<'a, Message> {
    let inks = crate::profile::inks(ctx, &shown.look, Mode::Card);
    let body = crate::profile::body::profile_body(ctx, shown, Mode::Card, width);
    let card = container(body)
        .width(width)
        .height(Length::Fill)
        .padding(iced::Padding::ZERO.bottom(crate::profile::FOOT))
        .clip(true)
        .style(crate::profile::frame_style(
            inks,
            ctx.look.theme.line,
            8.0,
            false,
        ));
    let since = ctx.profiles.effect.editor.as_ref().map(|(_, since)| *since);
    let card =
        crate::profile::cosmetic::dressed_since(ctx, shown, Mode::Card, width, card.into(), since);
    stack![
        card,
        opaque(Space::new().width(Length::Fill).height(Length::Fill))
    ]
    .into()
}

/// The choice's window over the editor.
pub(super) fn view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    kind: CollectibleKind,
    worn: Option<String>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    // Every frame at its own pace, replayed from the first pass's, as the
    // Shop's.
    let _thrifty = ctx.pictures.players.thrifty(crate::shop::FRAME_GAP);
    let plates = kind == CollectibleKind::Nameplate;
    let across = if plates {
        PLATE.width
    } else {
        3.0 * TILE.width + 2.0 * SPACING
    };
    let width = (across + PREVIEW + 2.0 * (PAD + GAP)).min(ctx.look.window.width - ROOM);
    let height = HEIGHT.min(ctx.look.window.height - ROOM);
    let label = |words: &'static str| {
        text(backcord_iced_kit::i18n::tr(words))
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text)
    };
    let core = ctx.state.profile_editor.as_ref();
    let wardrobe = core.map_or(&Wardrobe::Unasked, |core| &core.wardrobe);
    let busy = core.is_some_and(|core| core.wearing.is_some());
    // What's chosen of this kind: none when nothing is, else the SKU or
    // none to take it off.
    let chosen: Option<Option<&str>> = core
        .and_then(|core| core.chosen.as_ref())
        .filter(|(chosen_kind, _)| *chosen_kind == kind)
        .map(|(_, sku)| sku.as_deref());
    let worn = worn.as_deref();
    // What the tiles ring: the one chosen, else the one worn.
    let picked = chosen.unwrap_or(worn);
    let list = |tiles: Vec<Element<'a, Message>>| -> Element<'a, Message> {
        if plates {
            column(tiles).spacing(SPACING).into()
        } else {
            row(tiles)
                .spacing(SPACING)
                .wrap()
                .vertical_spacing(SPACING)
                .into()
        }
    };
    let item_tile = |item: &'a Collectible, locked: bool| -> Element<'a, Message> {
        let sku = item.sku.as_str();
        let pointed = editor.pointed.as_deref() == Some(sku);
        let point = |entered| message(Event::Point(item.sku.clone(), entered));
        let chosen = picked == Some(sku);
        let tile = mouse_area(tile(
            ctx,
            (item.name.as_str(), Role::Option { chosen }),
            picture(ctx, item, pointed),
            if plates { PLATE } else { TILE },
            locked,
            message(Event::Choose(kind, Some(item.sku.clone()))),
        ))
        .on_enter(point(true))
        .on_exit(point(false));
        // Two alike are told apart by name.
        iced::widget::tooltip(
            tile,
            controls::tip(theme, item.name.as_str()),
            iced::widget::tooltip::Position::Bottom,
        )
        .into()
    };
    let mut body = column![].spacing(SPACING);
    match wardrobe {
        Wardrobe::Loaded { .. } => {
            let (owned, shop, total) =
                items(wardrobe, kind, editor.shop_shown, &editor.wardrobe_query);
            let searching = !editor.wardrobe_query.trim().is_empty();
            let coming = core.is_some_and(|core| core.shop_coming);
            // A handful needs no search. The shop on its way has more: its
            // field coming with it would move the tiles under the pointer.
            if searching || coming || owned.len() + total > SEARCHED_FROM {
                body = body.push(
                    crate::form::field(
                        theme,
                        SEARCH,
                        backcord_iced_kit::i18n::tr("Search by name"),
                        &editor.wardrobe_query,
                    )
                    .size(14)
                    .padding(7)
                    .on_input(|query| message(Event::WardrobeFind(query))),
                );
            }
            let nothing = searching && !coming && owned.is_empty() && total == 0;
            let none = word_tile(
                ctx,
                Icon::Ban,
                "None",
                kind,
                Role::Option {
                    chosen: picked.is_none(),
                },
                message(Event::Choose(kind, None)),
            );
            let store = word_tile(
                ctx,
                Icon::Shop,
                "Shop",
                kind,
                Role::Button,
                message(Event::Shop(None)),
            );
            let mine = owned.into_iter().map(|item| item_tile(item, false));
            body = body.push(label(owned_title(kind)));
            body = if plates {
                body.push(row![none, store].spacing(SPACING))
                    .push(list(mine.collect()))
            } else {
                body.push(list([none, store].into_iter().chain(mine).collect()))
            };
            if !shop.is_empty() {
                let sold = shop.into_iter().map(|item| item_tile(item, true));
                body = body
                    .push(container(label("See What's in Shop")).padding([4, 0]))
                    .push(list(sold.collect()));
            }
            if coming {
                body = body
                    .push(container(label("See What's in Shop")).padding([4, 0]))
                    .push(crate::form::coming(
                        theme,
                        backcord_iced_kit::i18n::tr("Loading..."),
                    ));
            }
            if nothing {
                body = body.push(crate::form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("No results found"),
                ));
            }
            if total > editor.shop_shown {
                body = body.push(
                    container(action(
                        theme,
                        format!(
                            "{} ({})",
                            backcord_iced_kit::i18n::tr("Show More"),
                            total - editor.shop_shown
                        ),
                        Kind::Plain,
                        Some(message(Event::ShopMore)),
                    ))
                    .center_x(Length::Fill),
                );
            }
        }
        Wardrobe::Failed(error) => {
            body = body.push(
                text(backcord_iced_kit::i18n::t(error))
                    .size(14)
                    .color(theme.danger_text),
            );
        }
        _ => {
            body = body.push(crate::form::coming(
                theme,
                backcord_iced_kit::i18n::tr("Loading..."),
            ));
        }
    }
    let item = chosen.flatten().and_then(|sku| chosen_item(wardrobe, sku));
    let owned = |sku: &str| {
        matches!(wardrobe, Wardrobe::Loaded { owned, .. }
            if owned.iter().any(|mine| mine.kind == kind && mine.sku == sku))
    };
    let plate = match chosen {
        Some(_) => item.and_then(|item| item.picture.as_deref()),
        None => ctx
            .state
            .account_nameplate
            .as_ref()
            .map(|plate| &*plate.picture),
    };
    // Apply for one owned, or None, that isn't what's worn; Go to Shop for
    // the shop's.
    let can_wear = !busy
        && match chosen {
            Some(Some(sku)) => owned(sku) && worn != Some(sku),
            Some(None) => worn.is_some(),
            None => false,
        };
    let go = match item.filter(|item| !owned(&item.sku)) {
        Some(item) => action(
            theme,
            backcord_iced_kit::i18n::tr("Go to Shop"),
            Kind::Primary,
            Some(message(Event::Shop(Some(item.product.clone())))),
        ),
        None => action(
            theme,
            if busy {
                backcord_iced_kit::i18n::tr("Saving...")
            } else {
                backcord_iced_kit::i18n::tr("Apply")
            },
            Kind::Primary,
            can_wear.then(|| message(Event::Confirm(true))),
        ),
    };
    // How the last Apply went, else what only Nitro may wear.
    let (note, ink) = if let Some(error) = core.and_then(|core| core.wear_error.as_deref()) {
        (backcord_iced_kit::i18n::t(error), theme.danger_text)
    } else if core.is_some_and(|core| core.wear_saved) {
        let saved = backcord_iced_kit::i18n::tr("Saved on your profile.");
        (saved.to_owned(), theme.secondary)
    } else if kind == CollectibleKind::Effect && core.is_some_and(|core| !core.nitro()) {
        let nitro = backcord_iced_kit::i18n::tr("Discord lets only Nitro wear a profile effect.");
        (nitro.to_owned(), theme.muted)
    } else if let Some(item) = item {
        // What's chosen, by name.
        (item.name.clone(), theme.secondary)
    } else {
        (String::new(), theme.muted)
    };
    let head =
        container(text(title(kind)).size(20).font(SEMIBOLD).color(theme.text)).padding([16.0, PAD]);
    let foot = row![
        text(note).size(14).color(ink).width(Length::Fill),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Wardrobe(None)))
        ),
        go,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .padding([16.0, PAD]);
    // The head and foot take about 130 of the window's height.
    let shown = preview(ctx, &editor.shown, kind, plate, height - 130.0);
    let list = scroll_view(
        container(body.width(across)).padding(iced::Padding::ZERO.left(PAD).bottom(PAD)),
    )
    .width(Length::Fill)
    .height(Length::Fill);
    let ground = theme.sidebar;
    let card = container(column![
        head,
        row![
            list,
            container(shown).padding(iced::Padding::ZERO.right(PAD))
        ]
        .spacing(GAP)
        .height(Length::Fill),
        controls::bar(theme.line, Length::Fill, 1.0),
        foot,
    ])
    .width(width)
    .height(height)
    .clip(true)
    .style(move |_| rounded(ground, 16).shadow(crate::style::window_shadow()));
    // The frosted window under its see-through ground, as the dialogs'.
    let card = backcord_iced_kit::widgets::frost::Frost::new([16.0; 4], card);
    let close = ctx
        .look
        .icon_button(
            Icon::X,
            backcord_iced_kit::i18n::tr("Close"),
            message(Event::Wardrobe(None)),
        )
        .size(32.0, 20)
        .below();
    let mut card = stack![card, placed(close, width - 32.0 - 12.0, 12.0)];
    if editor.confirming
        && let Some(chosen) = chosen
    {
        card = card.push(confirmation(ctx, kind, chosen, item, width, height));
    }
    let dim = Color {
        a: 0.5,
        ..Color::BLACK
    };
    let backdrop = mouse_area(
        container(Space::new())
            // Tab stays in the window over it (`app::focus`).
            .id(iced::widget::Id::new(controls::DIMMED))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(dim)),
    )
    .on_press(message(Event::Wardrobe(None)));
    opaque(stack![
        opaque(backdrop),
        container(crate::widgets::motion::grow(opaque(card))).center(Length::Fill)
    ])
}

/// Asks, over the window, whether to wear what's chosen, or take its kind
/// off.
fn confirmation<'a>(
    ctx: crate::ctx::Ctx<'a>,
    kind: CollectibleKind,
    chosen: Option<&'a str>,
    item: Option<&'a Collectible>,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let what = kind_name(kind);
    let question = match item {
        Some(item) => format!(
            "{} «{}» {}",
            backcord_iced_kit::i18n::tr("Wear"),
            item.name,
            backcord_iced_kit::i18n::tr("on your profile?")
        ),
        None => format!(
            "{} {}",
            backcord_iced_kit::i18n::tr("Take off the profile's"),
            what.to_lowercase()
        ),
    };
    let box_ = container(
        column![
            text(backcord_iced_kit::i18n::tr("Change your profile"))
                .size(18)
                .font(SEMIBOLD)
                .color(theme.text),
            text(question).size(14).color(theme.text),
            text(backcord_iced_kit::i18n::tr(
                "Discord saves it at once, and everyone sees it."
            ))
            .size(14)
            .color(theme.muted),
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Plain,
                    Some(message(Event::Confirm(false)))
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Confirm"),
                    Kind::Primary,
                    Some(message(Event::Wear(kind, chosen.map(str::to_owned))))
                ),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(20)
        .width(400),
    )
    .style({
        let ground = theme.panel;
        move |_| rounded(ground, 12).shadow(crate::style::window_shadow())
    });
    let dim = Color {
        a: 0.5,
        ..Color::BLACK
    };
    opaque(stack![
        mouse_area(
            container(Space::new())
                // Tab stays in the question (`app::focus`).
                .id(iced::widget::Id::new(controls::DIMMED))
                .width(width)
                .height(height)
                .style(move |_| rounded(dim, 16))
        )
        .on_press(message(Event::Confirm(false))),
        container(opaque(box_))
            .width(width)
            .height(height)
            .center(Length::Fill),
    ])
}
