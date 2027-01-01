//! Discord's Shop: its screen's cards, priced and owned, the details a card
//! opens, and the checkout, which shows the payment method and the total
//! before its Buy.

use std::sync::Arc;

use backcord_core::{
    application::{Action, DmScreen, Navigation, ShopFilter, ShopInput, ShopPay},
    chat::{Event, PaymentMethod, Picture, Pixels},
};
use iced::{
    Pixels as Px, Rectangle, Size,
    advanced::text::{Paragraph as _, Shaping, Wrapping},
};
use iced_test::{Simulator, selector::Candidate};

use super::{change, interact, preview, shows};
use crate::app::{App, Message};

/// The preview's Shop open.
fn shop() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    let _ = app.sync();
    (app, folder)
}

/// Where the text reading `words` is in the window.
fn bounds(app: &App, words: &str) -> Rectangle {
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.find(words)
        .expect(words)
        .visible_bounds()
        .expect("in view")
}

/// How wide `words` are on one line at 12 px, the least the Shop writes
/// in: a text shown narrower on one line spills past its room.
pub(super) fn one_line_width(words: &str) -> f32 {
    iced::advanced::graphics::text::Paragraph::with_text(iced::advanced::Text {
        content: words,
        bounds: Size::INFINITE,
        size: Px(12.0),
        line_height: iced::advanced::text::LineHeight::default(),
        font: crate::fonts::REGULAR,
        align_x: iced::advanced::text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::None,
    })
    .min_width()
}

/// The words `ui` shows that don't stay inside `area`: past its sides, or
/// on one line wider than the room they were given, so drawn past it
/// (neither wrapped nor ended in "…").
pub(super) fn spilling(ui: &mut Simulator<'_, Message>, area: Rectangle) -> Vec<String> {
    let mut found = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content, bounds, ..
        } = candidate
            && !content.trim().is_empty()
        {
            let outside =
                bounds.x < area.x - 0.5 || bounds.x + bounds.width > area.x + area.width + 0.5;
            // Two lines of the smallest size: wrapped, so as wide as its room.
            let wrapped = bounds.height >= 2.0 * 12.0 * 1.3 - 0.5;
            let past = !wrapped && one_line_width(content) > bounds.width + 1.0;
            if outside || past {
                found.push(format!("{content:?} at {bounds:?}"));
            }
        }
        None::<()>
    });
    found
}

#[test]
fn the_shop_shows_prices_and_its_checkout_the_total_before_buy() {
    let (mut app, _folder) = preview();
    // Tall enough for every card: only those near the view are built.
    app.shell.frame.height = 3000.0;
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Shop));
    let _ = app.sync();
    assert!(shows(&app, "Search the Shop") || shows(&app, "Ghostly"));
    assert!(shows(&app, "Ghost"));
    assert!(shows(&app, "€5.99 or 1,200 Orbs"));
    assert!(shows(&app, "Owned"), "Wisp is the account's");
    let met = super::keyed(&app);
    assert!(
        met.iter().any(|(words, _, _)| words.contains("Ghost")),
        "a card is a button to the keyboard: {met:?}"
    );
    // The filters narrow it.
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::Bundles)));
    let _ = app.sync();
    assert!(shows(&app, "Haunted") && !shows(&app, "Bonsai"));
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::All)));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Ghost").expect("Ghost's card");
    });
    assert!(shows(&app, "Claim with Orbs") && shows(&app, "Buy Gift"));
    interact(&mut app, |ui| {
        ui.click("Buy").expect("Buy");
    });
    assert!(shows(&app, "Checkout"));
    assert!(shows(&app, "Visa ending in 4242"));
    assert!(shows(&app, "Total Due"));
    assert!(shows(&app, "€5.99 (EUR)"));
    // Buy is the only thing that buys; the preview can't.
    interact(&mut app, |ui| {
        ui.click("Buy").expect("the checkout's Buy");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    app.client.dispatch(Action::Shop(ShopInput::CloseCheckout));
    let _ = app.sync();
    assert!(!shows(&app, "Total Due"));
}

/// A card's picture is made once, at the screen's pixels, each time a
/// filter shows its card, and its card doesn't move as it comes.
#[test]
fn a_cards_picture_is_made_once_each_time_it_shows() {
    const ART: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/13/a/static";
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        for product in catalog
            .categories
            .iter_mut()
            .flat_map(|category| category.products.iter_mut())
        {
            if product.name == "Haunted" {
                product.picture = Some(ART.into());
            }
        }
    });
    assert!(
        crate::shop::pictures(app.ctx())
            .iter()
            .any(|url| url == ART),
        "asked for as its card is in view"
    );
    let before = bounds(&app, "Haunted");
    // As large as a frame's layer comes: its card shows a copy the
    // fitter's thread makes, off the view.
    let picture = Arc::new(Picture {
        width: 460,
        height: 800,
        rgba: Pixels::new(460, 800, vec![200; 460 * 800 * 4]),
        ..Default::default()
    });
    app.client.apply(Event::Picture {
        url: ART.into(),
        picture: picture.clone(),
    });
    let _ = app.sync();
    assert_eq!(bounds(&app, "Haunted"), before, "the card keeps its place");
    app.win.pictures.fitter.borrow_mut().make_asked(&picture);
    assert_eq!(bounds(&app, "Haunted"), before, "the card keeps its place");
    let copies = app.win.pictures.fitter.borrow().copies(&picture);
    assert_eq!(copies.len(), 1, "one copy, at the card's size");
    // Hidden by a filter, a picture this large goes; shown again, it's asked
    // for (from the disk) and one copy made.
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::Decorations)));
    let _ = app.sync();
    assert!(!app.client.state().pictures.contains_key(ART));
    app.client
        .dispatch(Action::Shop(ShopInput::Filter(ShopFilter::All)));
    let _ = app.sync();
    assert!(
        crate::shop::pictures(app.ctx())
            .iter()
            .any(|url| url == ART)
    );
    app.client.apply(Event::Picture {
        url: ART.into(),
        picture: picture.clone(),
    });
    let _ = app.sync();
    let _ = shows(&app, "Haunted");
    app.win.pictures.fitter.borrow_mut().make_asked(&picture);
    let _ = shows(&app, "Haunted");
    assert_eq!(app.win.pictures.fitter.borrow().copies(&picture).len(), 1);
    // The core keeps it while the Shop shows.
    assert!(app.client.state().pictures.contains_key(ART));
}

/// A bundle whose own art doesn't come shows a picture of what it gives
/// once it's late, not before, and its own as soon as it comes.
#[test]
fn a_bundles_card_shows_an_items_picture_while_its_art_is_late() {
    use backcord_core::chat::{Collectible, CollectibleKind};
    const ART: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/bundle-fg-static/13";
    const PART: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/131/static";
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        for product in catalog
            .categories
            .iter_mut()
            .flat_map(|category| category.products.iter_mut())
            .filter(|product| product.name == "Haunted")
        {
            product.picture = Some(ART.into());
            product.items = vec![Collectible {
                kind: CollectibleKind::Decoration,
                sku: "131".into(),
                product: "13".into(),
                name: "Haunted".into(),
                picture: Some(PART.into()),
                frame: Vec::new(),
                effect: None,
            }];
        }
    });
    // Large enough for the fitter's thread to make its copies, which tell
    // what's drawn.
    let picture = || {
        Arc::new(Picture {
            width: 400,
            height: 400,
            rgba: Pixels::new(400, 400, vec![200; 400 * 400 * 4]),
            ..Default::default()
        })
    };
    let (part, art) = (picture(), picture());
    let drawn = |app: &App, picture: &Arc<Picture>| {
        let _ = shows(app, "Haunted");
        let mut fitter = app.win.pictures.fitter.borrow_mut();
        fitter.make_asked(picture);
        !fitter.copies(picture).is_empty()
    };
    app.client.apply(Event::Picture {
        url: PART.into(),
        picture: part.clone(),
    });
    let _ = app.sync();
    assert!(!drawn(&app, &part), "its own art is on its way");
    let soon = std::time::Instant::now() + std::time::Duration::from_secs(60);
    crate::shop::late(&mut app, soon);
    assert!(app.client.state().shop.is_late(ART));
    assert!(drawn(&app, &part), "in place of the glyph");
    app.client.apply(Event::Picture {
        url: ART.into(),
        picture: art.clone(),
    });
    let _ = app.sync();
    assert!(drawn(&app, &art), "its own once it comes");
}

/// The checkout's words stay inside it, wrapped or ended in "…", in a
/// window as narrow as it goes and at a large zoom: a long name, a long
/// payment method, the friends to give it to, the price lines, the terms
/// and the buttons, paying with money, with Orbs, and as a gift.
#[test]
fn the_checkouts_words_stay_inside_it_in_a_narrow_window() {
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        catalog.categories[0].products[0].name =
            "Ghost of the Haunted Mansion's Longest Corridor, Deluxe Collector's Edition".into();
        catalog.sources.push(PaymentMethod {
            id: "2".into(),
            kind: 2,
            brand: None,
            last_4: None,
            email: Some("someone.with.a.rather.long.address@example-mail-provider.com".into()),
            invalid: false,
            default: false,
        });
    });
    for width in [328.0, 420.0, 1120.0] {
        app.shell.frame = Size::new(width, 600.0);
        crate::window_bar::fit_window(&mut app);
        for (pay, gift) in [
            (ShopPay::Money, false),
            (ShopPay::Orbs, false),
            (ShopPay::Money, true),
        ] {
            app.client.dispatch(Action::Shop(ShopInput::Checkout {
                sku: "11".into(),
                pay,
                gift,
            }));
            let _ = app.sync();
            let window = app.ctx().look.window;
            assert!(window.width <= width, "the window as narrow as asked");
            let across = crate::shop::dialog_width(480.0, window.width);
            let card = Rectangle::new(
                iced::Point::new((window.width - across) / 2.0, 0.0),
                Size::new(across, window.height),
            );
            let spilt = {
                let view = crate::shop::view(app.ctx()).expect("the checkout");
                let mut ui = Simulator::with_size(iced::Settings::default(), window, view);
                spilling(&mut ui, card)
            };
            assert!(
                spilt.is_empty(),
                "{width} px, {pay:?}, gift {gift}: {spilt:#?}"
            );
            app.client.dispatch(Action::Shop(ShopInput::CloseCheckout));
        }
    }
}

/// The checkout's Italian, longer than its English, stays inside it as
/// narrow as it goes: each price line, the terms and its buttons, laid out
/// as the checkout lays them out.
#[test]
fn the_checkouts_italian_stays_inside_it_as_narrow_as_it_goes() {
    let italian: std::collections::HashMap<&str, &str> =
        include_str!("../../../backcord-iced-kit/src/i18n.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
    let it = |english: &'static str| -> &'static str {
        italian
            .get(english)
            .copied()
            .unwrap_or_else(|| panic!("{english:?} has an Italian line"))
    };
    let (app, _folder) = shop();
    let ctx = app.ctx();
    let theme = ctx.look.theme;
    // The narrowest checkout's room, inside its padding.
    let room = crate::shop::dialog_width(480.0, 0.0) - 40.0;
    let lines = [
        ("Subtotal", "1.234,56 €"),
        ("Taxes included", "271,60 €"),
        ("Total Due", "1.506,16 € (EUR)"),
        ("Your Orbs", "12.000 Orbs"),
        ("Left after", "10.800 Orbs"),
    ];
    let mut parts: Vec<iced::Element<'_, Message>> = lines
        .iter()
        .map(|(label, value)| crate::shop::total_line(ctx, it(label), (*value).into(), true))
        .collect();
    for pay in [ShopPay::Money, ShopPay::Orbs] {
        parts.push(crate::shop::paragraph(
            it(crate::shop::terms(pay)),
            12,
            iced::Color::WHITE,
        ));
        // The checkout's buttons ([`crate::shop::checkout_buttons`]), in
        // Italian.
        let buy = match pay {
            ShopPay::Money => "Buy",
            ShopPay::Orbs => "Claim with Orbs",
        };
        parts.push(crate::shop::button_row(vec![
            crate::controls::action(theme, it("Cancel"), crate::controls::Kind::Ghost, None).into(),
            crate::controls::action(theme, it(buy), crate::controls::Kind::Primary, None).into(),
        ]));
    }
    let view: iced::Element<'_, Message> =
        iced::widget::container(iced::widget::Column::with_children(parts).spacing(8))
            .width(room)
            .into();
    let area = Rectangle::new(iced::Point::ORIGIN, Size::new(room, 2000.0));
    let mut ui = Simulator::with_size(iced::Settings::default(), Size::new(600.0, 2000.0), view);
    for words in [it("Total Due"), it("Claim with Orbs"), it("Cancel")] {
        assert!(ui.find(words).is_ok(), "{words:?} shows");
    }
    let spilt = spilling(&mut ui, area);
    assert!(spilt.is_empty(), "{spilt:#?}");
}

/// A moving picture: hello.gif, decoded `width` by `height` at most.
fn moving_picture(width: u32, height: u32) -> Arc<Picture> {
    let gif = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    );
    Arc::new(
        backcord_core::chat::decode_picture_at(std::path::Path::new(gif), width, height)
            .expect("decoded"),
    )
}

/// Whether the last view showed `picture` playing.
fn playing(app: &App, picture: &Arc<Picture>) -> bool {
    let at = Arc::as_ptr(picture) as usize;
    app.win
        .pictures
        .players
        .shown()
        .iter()
        .any(|key| key.0 == at)
}

/// A profile effect's thumbnail is a still: its preview plays the effect's
/// layers instead, each from its start for its duration, while its card is
/// in view, with a tick only when a layer shows or goes; none plays and no
/// tick is asked once the Shop closes.
#[test]
fn a_profile_effects_preview_plays_its_layers_while_in_view() {
    use backcord_core::chat::{EffectLayer, ProfileEffect};
    const THUMB: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/thumb";
    const INTRO: &str =
        "https://cdn.discordapp.com/media/v1/collectibles-shop/intro#effect-preview";
    const LOOP: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/loop#effect-preview";
    let (mut app, _folder) = shop();
    let layer = |src: &str, start, looped| EffectLayer {
        src: src.into(),
        x: 0,
        y: 0,
        start,
        duration: 1000,
        looped,
        loop_delay: 500,
    };
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        let glitter = catalog
            .categories
            .iter_mut()
            .flat_map(|category| category.products.iter_mut())
            .find(|product| product.sku == "21")
            .expect("Glitter");
        glitter.items[0].picture = Some(THUMB.into());
        glitter.items[0].effect = Some(ProfileEffect {
            sku: "21".into(),
            still: None,
            layers: vec![layer(INTRO, 0, false), layer(LOOP, 1500, true)],
        });
    });
    let intro = moving_picture(90, 176);
    for (url, picture) in [
        (
            THUMB,
            Arc::new(Picture {
                width: 90,
                height: 176,
                rgba: Pixels::new(90, 176, vec![90; 90 * 176 * 4]),
                ..Default::default()
            }),
        ),
        (INTRO, intro.clone()),
        (LOOP, moving_picture(90, 176)),
    ] {
        app.client.apply(Event::Picture {
            url: url.into(),
            picture,
        });
    }
    let _ = app.sync();
    // In view with no pointer near: its layers are asked for and kept while
    // it plays, its first plays, and a tick falls due as it goes, at
    // 1001 ms.
    assert!(app.pointed.shop_effect.running());
    assert!(
        crate::shop::pictures(app.ctx())
            .iter()
            .any(|url| url == LOOP)
    );
    assert!(
        app.client
            .state()
            .shop
            .pictures(true)
            .any(|url| url == LOOP)
    );
    let _ = shows(&app, "Glitter");
    assert!(playing(&app, &intro), "its first layer plays");
    let generation = app.pointed.shop_effect.generation();
    let wait = crate::shop::next_tick(
        &mut app.pointed.shop_effect,
        app.client.state(),
        true,
        generation,
        std::time::Instant::now(),
    )
    .expect("a tick as its first layer goes");
    assert!(
        wait <= std::time::Duration::from_millis(1001) && wait.as_millis() > 800,
        "{wait:?}"
    );
    assert_eq!(
        crate::shop::next_tick(
            &mut app.pointed.shop_effect,
            app.client.state(),
            true,
            generation - 1,
            std::time::Instant::now(),
        ),
        None,
        "an older tick does nothing"
    );
    assert_eq!(
        crate::shop::next_tick(
            &mut app.pointed.shop_effect,
            app.client.state(),
            false,
            generation,
            std::time::Instant::now(),
        ),
        None,
        "no tick while pictures don't play"
    );
    // The Shop closes with the card still in view: its clock stops, no
    // tick is asked, nothing plays.
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    assert_eq!(
        crate::shop::next_tick(
            &mut app.pointed.shop_effect,
            app.client.state(),
            true,
            generation,
            std::time::Instant::now(),
        ),
        None
    );
    assert!(!app.pointed.shop_effect.running());
    let _ = shows(&app, "Friends");
    assert!(!playing(&app, &intro));
}

/// The details of a profile effect play it as soon as they open, and stop
/// with them.
#[test]
fn an_effects_details_play_it_until_they_close() {
    use backcord_core::chat::{EffectLayer, ProfileEffect};
    const LAYER: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/l#effect-preview";
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        let glitter = catalog.categories[1]
            .products
            .iter_mut()
            .find(|product| product.sku == "21")
            .expect("Glitter");
        glitter.items[0].picture =
            Some("https://cdn.discordapp.com/media/v1/collectibles-shop/t".into());
        glitter.items[0].effect = Some(ProfileEffect {
            sku: "21".into(),
            still: None,
            layers: vec![EffectLayer {
                src: LAYER.into(),
                x: 0,
                y: 0,
                start: 0,
                duration: 2000,
                looped: true,
                loop_delay: 1000,
            }],
        });
    });
    let layer = moving_picture(90, 176);
    for (url, picture) in [
        (
            "https://cdn.discordapp.com/media/v1/collectibles-shop/t",
            moving_picture(90, 176),
        ),
        (LAYER, layer.clone()),
    ] {
        app.client.apply(Event::Picture {
            url: url.into(),
            picture,
        });
    }
    let _ = app.update(Message::Shop(crate::shop::Event::Input(
        ShopInput::Details(Some("21".into())),
    )));
    assert!(app.pointed.shop_effect.running(), "its clock runs");
    let _ = shows(&app, "Glitter");
    assert!(playing(&app, &layer), "its layer plays");
    let _ = app.update(Message::Shop(crate::shop::Event::Input(
        ShopInput::Details(None),
    )));
    // Its card, in view again, plays on its own until it's out of sight.
    let _ = app.update(Message::Shop(crate::shop::Event::Input(ShopInput::Filter(
        ShopFilter::Decorations,
    ))));
    assert!(!app.pointed.shop_effect.running(), "and stops");
}

/// Only the cards in view and a little beyond are built, however many the
/// catalog has; those in view are what the core is told of, whose previews
/// play, and scrolling on moves both along. A filter starts at the top.
#[test]
fn only_the_cards_in_view_are_built_and_play() {
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        let category = &mut catalog.categories[0];
        let made = category.products[0].clone();
        category.products = (0..300)
            .map(|index| {
                let mut product = made.clone();
                product.sku = format!("m{index}");
                product.name = format!("Many {index}");
                product.items[0].picture = Some(format!(
                    "https://cdn.discordapp.com/media/v1/collectibles-shop/{index}/static"
                ));
                product
            })
            .collect();
    });
    let built = |app: &App| {
        let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        (0..300)
            .filter(|index| ui.find(format!("Many {index}").as_str()).is_ok())
            .collect::<Vec<usize>>()
    };
    let first = built(&app);
    assert!(first.contains(&0) && first.len() < 60, "{first:?}");
    let in_view = app.client.state().shop.in_view.clone();
    assert_eq!(in_view[0], "m0");
    assert!(in_view.len() <= first.len(), "{in_view:?}");
    let moving = "https://cdn.discordapp.com/media/v1/collectibles-shop/0/animated";
    let shown = |app: &App, url: &str| app.client.state().shop.pictures(true).any(|it| it == url);
    assert!(shown(&app, moving), "it plays with no pointer on it");
    assert!(
        !shown(
            &app,
            "https://cdn.discordapp.com/media/v1/collectibles-shop/299/static"
        ),
        "far off, it isn't asked for"
    );
    app.pointed.shop.scrolled(crate::sync::Scroll {
        offset: 5000.0,
        height: 500.0,
    });
    let _ = app.sync();
    let flown_past = app.client.state().shop.in_view.clone();
    assert!(
        flown_past.is_empty(),
        "as it moves, none begins: {flown_past:?}"
    );
    let near = "https://cdn.discordapp.com/media/v1/collectibles-shop/";
    assert!(
        app.client
            .state()
            .shop
            .pictures(true)
            .any(|it| it.starts_with(near)),
        "their stills are asked for"
    );
    app.pointed.shop.at_rest();
    let _ = app.sync();
    let later = app.client.state().shop.in_view.clone();
    assert!(!later.is_empty() && !later.contains(&"m0".to_owned()));
    assert!(!shown(&app, moving), "out of view, it's let go of");
    let _ = app.update(Message::Shop(crate::shop::Event::Input(ShopInput::Search(
        "many".into(),
    ))));
    assert_eq!(app.client.state().shop.in_view[0], "m0", "from the top");
}

/// A group of variants has one card, whose swatches change it without
/// opening it; a category's banner is asked for with the cards near it, and
/// its words stay inside it.
#[test]
fn a_groups_card_has_swatches_and_a_category_its_banner() {
    use backcord_core::chat::ShopVariant;
    const BANNER: &str = "https://cdn.discordapp.com/app-assets/banner.png";
    let (mut app, _folder) = shop();
    change(&mut app, |state| {
        state.shop.catalogs += 1;
        let catalog = state.shop.catalog.value.as_mut().expect("the preview's");
        let category = &mut catalog.categories[0];
        category.banner = Some(BANNER.into());
        let made = category.products[0].clone();
        category.products = (0..6)
            .map(|index| {
                let mut product = made.clone();
                product.sku = format!("v{index}");
                product.name = format!("Ghost {index}");
                product.variant = Some(ShopVariant {
                    base: "v".into(),
                    label: format!("Colour {index}"),
                    colour: Some(0x0033_66FF),
                });
                product
            })
            .collect();
    });
    assert!(shows(&app, "Ghost 0") && !shows(&app, "Ghost 1"));
    assert!(shows(&app, "+3"), "three swatches, then how many more");
    assert!(shows(&app, "Ghostly") && shows(&app, "Spooky things"));
    let asked = app
        .client
        .state()
        .shop
        .pictures(true)
        .any(|it| it == BANNER);
    assert!(asked, "the banner's picture is asked for");
    // The second swatch: 14 px each, 4 apart, before the "+3".
    let more = bounds(&app, "+3");
    let second = iced::Point::new(more.x - 4.0 - 14.0 - 4.0 - 7.0, more.center_y());
    interact(&mut app, |ui| {
        ui.point_at(second);
        ui.simulate(iced_test::simulator::click());
    });
    assert!(shows(&app, "Ghost 1") && !shows(&app, "Ghost 0"));
    assert_eq!(app.client.state().shop.details, None, "the card stays shut");
    // Chosen past those shown, it takes the last one's place.
    app.client
        .dispatch(Action::Shop(ShopInput::Variant("v5".into())));
    let _ = app.sync();
    assert!(shows(&app, "Ghost 5") && shows(&app, "+3"));
}

/// A name with no spaces and long Italian-length words, for the screens
/// whose texts must stay inside.
const LONG_NAME: &str = "DiceyTheMostExtraordinarilyLongApplicationNameWithoutAnySpaces_1234567890";
const LONG_WORDS: &str = "Tira i dadi con gli amici e tieni traccia dei punteggi della campagna più lunga che il tuo gruppo abbia mai giocato";

/// What `view` shows, laid out `room` wide, that spills past it.
fn spilt_in(view: iced::Element<'_, Message>, room: f32, expect: &str) -> Vec<String> {
    let view: iced::Element<'_, Message> = iced::widget::container(view).width(room).into();
    let mut ui = Simulator::with_size(
        iced::Settings::default(),
        Size::new(room + 200.0, 3000.0),
        view,
    );
    assert!(ui.find(expect).is_ok(), "{expect:?} shows");
    // An avatar's initial is laid out as wide as its glyph, which the
    // estimate of a line's width overshoots; it sits inside its circle.
    spilling(
        &mut ui,
        Rectangle::new(iced::Point::ORIGIN, Size::new(room, 3000.0)),
    )
    .into_iter()
    .filter(|found| !found.starts_with("\"D\" at"))
    .collect()
}

/// The App Directory's results and an app's page keep their words inside
/// a narrow column: a name with no spaces, a long description, its
/// command and its buttons wrap.
#[test]
fn the_app_directorys_words_stay_inside_a_narrow_column() {
    use backcord_core::application::DirectoryInput;
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Apps));
    let _ = app.sync();
    change(&mut app, |state| {
        let page = state
            .app_directory
            .results
            .value
            .as_mut()
            .expect("the preview's apps");
        page.apps[0].name = LONG_NAME.into();
        page.apps[0].summary = LONG_WORDS.into();
        page.pages = 3;
    });
    for room in [300.0, 520.0] {
        let spilt = spilt_in(crate::app_directory::screen(app.ctx()), room, LONG_NAME);
        assert!(spilt.is_empty(), "{room}: {spilt:#?}");
    }
    app.client
        .dispatch(Action::AppDirectory(DirectoryInput::Open(Some(
            "1450000000000000001".into(),
        ))));
    change(&mut app, |state| {
        let (_, page) = state.app_directory.app.as_mut().expect("its page");
        let found = page.value.as_mut().expect("the preview's page");
        found.listing.name = LONG_NAME.into();
        found.description = LONG_WORDS.repeat(3);
        found.commands[0].name = LONG_NAME.to_lowercase();
        found.commands[0].description = LONG_WORDS.into();
    });
    assert!(shows(&app, "Add to Server") || present_in(&app, "Add to Server"));
    for room in [300.0, 520.0] {
        let spilt = spilt_in(
            crate::app_directory::screen(app.ctx()),
            room,
            "Popular Commands",
        );
        assert!(spilt.is_empty(), "{room}: {spilt:#?}");
    }
}

/// Back from an app's page returns to where the results were left; another
/// page of them, category or search starts at the top.
#[test]
fn back_from_an_app_returns_to_its_place_in_the_directory() {
    use backcord_core::application::DirectoryInput;
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Apps));
    let _ = app.sync();
    app.app_directory_at = 480.0;
    let _ = app.update(Message::AppDirectory(DirectoryInput::Open(Some(
        "1450000000000000001".into(),
    ))));
    assert!(app.client.state().app_directory.app.is_some());
    let _ = app.update(Message::AppDirectory(DirectoryInput::Open(None)));
    assert!(app.client.state().app_directory.app.is_none());
    assert_eq!(app.app_directory_at, 480.0);
    let _ = app.update(Message::AppDirectory(DirectoryInput::Category(None)));
    assert_eq!(app.app_directory_at, 0.0);
}

/// Whether the view has `words` anywhere, in view or not.
fn present_in(app: &App, words: &str) -> bool {
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.find(words).is_ok()
}

/// The App Launcher keeps an Activity named with no spaces, its long
/// description and the note to join a call inside it, as narrow as it
/// goes.
#[test]
fn the_app_launchers_words_stay_inside_it() {
    let (mut app, _folder) = preview();
    app.composer.launcher = Some(crate::app_launcher::Launcher {
        room: "discord:1:2".into(),
        query: String::new(),
        shelf: Some(Ok(vec![backcord_core::activity_host::Listed {
            application: "9".into(),
            name: LONG_NAME.into(),
            description: LONG_WORDS.into(),
            icon: None,
            age_gated: false,
        }])),
    });
    let open = app.composer.launcher.as_ref().unwrap();
    let room = crate::shop::dialog_width(480.0, 0.0);
    let spilt = spilt_in(
        crate::app_launcher::view(app.ctx(), open, false),
        room,
        LONG_NAME,
    );
    assert!(spilt.is_empty(), "{spilt:#?}");
}

/// An app's store's checkout keeps a SKU and an app named with no spaces,
/// long Italian words, the payment methods and the totals inside it, and
/// so does its confirmation, which Buy opens instead of buying.
#[test]
fn an_app_purchase_and_its_confirmation_stay_inside_the_dialog() {
    use backcord_core::application::AppPurchaseInput;
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::AppPurchase(AppPurchaseInput::Open {
            app: "1450000000000000001".into(),
            sku: "1650000000000000001".into(),
        }));
    change(&mut app, |state| {
        let purchase = state.app_purchase.as_mut().expect("the preview's purchase");
        let (sku, _) = purchase.listing.value.as_mut().expect("its listing");
        sku.name = LONG_NAME.into();
        sku.app_name = LONG_NAME.to_uppercase();
        sku.summary = LONG_WORDS.into();
    });
    let room = crate::shop::dialog_width(440.0, 0.0);
    let spilt = spilt_in(
        crate::app_purchase::view(app.ctx()).unwrap(),
        room,
        LONG_NAME,
    );
    assert!(spilt.is_empty(), "{spilt:#?}");
    assert!(present_in(&app, "Total Due"), "the total before Buy");
    app.client
        .dispatch(Action::AppPurchase(AppPurchaseInput::Buy));
    let _ = app.sync();
    assert!(
        app.client.state().app_purchase.as_ref().unwrap().confirming,
        "Buy only confirms"
    );
    let spilt = spilt_in(
        crate::app_purchase::view(app.ctx()).unwrap(),
        room,
        "Confirm your purchase",
    );
    assert!(spilt.is_empty(), "{spilt:#?}");
}
