//! Upscale's Sharpness slider and AI Upscale's strength: followed as
//! they're dragged, kept once let go, and played again by a new window.
//! Upscale and AI Upscale: one at a time, greyed on the CPU, and their rows
//! fit their menus in Italian. AI Smoothness: off by default, with either
//! Upscale or alone, kept for the run, greyed on the CPU, and fitting too.

use super::preview;
use crate::call::Event;

#[test]
fn upscale_sharpness_is_followed_and_remembered() {
    let (mut app, folder) = preview();
    // Other tests' windows play their settings as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::Sharpness(30, false));
    assert_eq!(crate::upscale::sharpness(), 30, "followed as it's dragged");
    assert_eq!(
        stored().upscale_sharpness,
        None,
        "a drag's steps aren't saved"
    );
    let _ = crate::call::update(&mut app, Event::Sharpness(140, true));
    assert_eq!(
        stored().upscale_sharpness,
        Some(100),
        "no further than 100%"
    );
    let _ = crate::call::update(&mut app, Event::Sharpness(40, true));
    assert_eq!(stored().upscale_sharpness, Some(40));
    // A new window sharpens as kept, and at the default with none.
    crate::layout::Voice::default().play_volumes();
    assert_eq!(
        crate::upscale::sharpness(),
        crate::upscale::DEFAULT_SHARPNESS
    );
    stored().play_volumes();
    assert_eq!(crate::upscale::sharpness(), 40);
    crate::layout::Voice::default().play_volumes();
}

#[test]
fn ai_upscale_strength_is_followed_and_remembered() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::AiStrength(30, false));
    assert_eq!(
        crate::upscale::ai::strength(),
        30,
        "followed as it's dragged"
    );
    assert_eq!(
        stored().ai_upscale_strength,
        None,
        "a drag's steps aren't saved"
    );
    let _ = crate::call::update(&mut app, Event::AiStrength(140, true));
    assert_eq!(
        stored().ai_upscale_strength,
        Some(100),
        "no further than 100%"
    );
    let _ = crate::call::update(&mut app, Event::AiStrength(55, true));
    assert_eq!(stored().ai_upscale_strength, Some(55));
    crate::layout::Voice::default().play_volumes();
    assert_eq!(
        crate::upscale::ai::strength(),
        crate::upscale::ai::DEFAULT_STRENGTH
    );
    stored().play_volumes();
    assert_eq!(crate::upscale::ai::strength(), 55);
    crate::layout::Voice::default().play_volumes();
}

#[test]
fn upscale_and_ai_upscale_are_one_at_a_time_and_kept_for_the_run() {
    use crate::{
        call::popups::person::{choose_upscale, upscale_rows},
        controls::Check,
        upscale::Kind,
    };
    let (mut app, _folder) = preview();
    let (video, other) = ("stream:1", "2");
    let ticks = |app: &crate::app::App| -> Vec<Check> {
        let menu = app.win.menu.as_ref().expect("the menu stays open");
        menu.rows.iter().map(|row| row.check).collect()
    };
    let rows = upscale_rows(&app, video, ("Upscale", "AI Upscale"));
    app.win.menu = Some(crate::menus::Menu::new(iced::Point::ORIGIN, rows.to_vec()));
    assert_eq!(
        ticks(&app),
        [Check::Box(false), Check::Box(false)],
        "off by default"
    );
    choose_upscale(&mut app, video, Kind::Plain, Some(true));
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Plain));
    // AI Upscale ticked takes Upscale off, and the open menu shows it.
    choose_upscale(&mut app, video, Kind::Ai, Some(true));
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Ai));
    assert_eq!(ticks(&app), [Check::Box(false), Check::Box(true)]);
    // And the other way.
    choose_upscale(&mut app, video, Kind::Plain, None);
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Plain));
    assert_eq!(ticks(&app), [Check::Box(true), Check::Box(false)]);
    // Unticking the one not chosen changes nothing.
    choose_upscale(&mut app, video, Kind::Ai, Some(false));
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Plain));
    // Another video's choice is its own.
    choose_upscale(&mut app, other, Kind::Ai, Some(true));
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Plain));
    // Kept while the call runs: a menu opened again shows each choice.
    let again = upscale_rows(&app, other, ("Upscale", "AI Upscale"));
    assert_eq!(
        again.map(|row| row.check),
        [Check::Box(false), Check::Box(true)]
    );
    // Flipped off, it's neither.
    choose_upscale(&mut app, other, Kind::Ai, None);
    assert_eq!(app.call.upscaled.get(other), None);
}

#[test]
fn ai_upscale_is_greyed_on_the_cpu_with_why() {
    let (app, _folder) = preview();
    // The tests draw with the CPU's renderer.
    assert!(!crate::renderer::gpu());
    let [plain, ai] = crate::call::popups::person::upscale_rows(
        &app,
        "1",
        ("Upscale Camera", "AI Upscale Camera"),
    );
    assert!(!plain.disabled);
    assert!(ai.disabled);
    assert_eq!(ai.subtitle.as_deref(), Some("Requires the graphics card"));
}

#[test]
fn the_upscale_rows_fit_their_menus_in_italian() {
    use crate::menus::{MenuAct, MenuRow};
    // The window's fonts, which the rows are measured in.
    let (_app, _folder) = preview();
    let table = include_str!("../../../backcord-iced-kit/src/i18n.tsv");
    let italian = |english: &str| -> String {
        table
            .lines()
            .find_map(|line| {
                line.split_once('\t')
                    .filter(|(entry, _)| *entry == english)
                    .map(|(_, italian)| italian.to_owned())
            })
            .unwrap_or_else(|| panic!("{english} has its Italian"))
    };
    for (plain, ai) in [
        ("Upscale", "AI Upscale"),
        ("Upscale Camera", "AI Upscale Camera"),
        ("Upscale Stream", "AI Upscale Stream"),
    ] {
        let rows = [
            MenuRow {
                check: crate::controls::Check::Box(false),
                ..MenuRow::plain(MenuAct::Upscale, italian(plain))
            },
            MenuRow {
                check: crate::controls::Check::Box(true),
                disabled: true,
                subtitle: Some(italian("Requires the graphics card").into()),
                ..MenuRow::plain(MenuAct::AiUpscale, italian(ai))
            },
        ];
        let width = crate::menus::fit(&rows, false);
        assert!(
            width <= crate::menus::FIELD_WIDTH,
            "{}: {width} past the menu's {}",
            italian(ai),
            crate::menus::FIELD_WIDTH
        );
    }
    for smooth in [
        "AI Smoothness",
        "AI Smoothness Camera",
        "AI Smoothness Stream",
    ] {
        let rows = [MenuRow {
            check: crate::controls::Check::Box(true),
            disabled: true,
            subtitle: Some(italian("Requires the graphics card").into()),
            ..MenuRow::plain(MenuAct::Smooth, italian(smooth))
        }];
        let width = crate::menus::fit(&rows, false);
        assert!(
            width <= crate::menus::FIELD_WIDTH,
            "{}: {width} past the menu's {}",
            italian(smooth),
            crate::menus::FIELD_WIDTH
        );
    }
    for slider in ["Sharpness", "AI Strength"] {
        assert!(italian(slider).chars().count() <= 16, "{slider}'s label");
    }
}

#[test]
fn ai_smoothness_goes_with_either_upscale_and_is_kept_for_the_run() {
    use crate::{
        call::popups::person::{choose_smooth, choose_upscale, smooth_row},
        controls::Check,
        upscale::Kind,
    };
    let (mut app, _folder) = preview();
    let (video, other) = ("stream:1", "2");
    let row = smooth_row(&app, video, "AI Smoothness");
    assert_eq!(row.check, Check::Box(false), "off by default");
    app.win.menu = Some(crate::menus::Menu::new(iced::Point::ORIGIN, vec![row]));
    choose_smooth(&mut app, video, None);
    assert!(app.call.smoothed.contains(video));
    let ticked = app.win.menu.as_ref().map(|menu| menu.rows[0].check);
    assert_eq!(ticked, Some(Check::Box(true)), "the open menu follows");
    // With Upscale, then AI Upscale: both stay.
    choose_upscale(&mut app, video, Kind::Plain, Some(true));
    assert!(app.call.smoothed.contains(video));
    choose_upscale(&mut app, video, Kind::Ai, Some(true));
    assert!(app.call.smoothed.contains(video));
    assert_eq!(app.call.upscaled.get(video), Some(&Kind::Ai));
    // Upscale off leaves it on.
    choose_upscale(&mut app, video, Kind::Ai, Some(false));
    assert!(app.call.smoothed.contains(video));
    // Another video's is its own; a menu opened again shows each.
    assert_eq!(
        smooth_row(&app, other, "AI Smoothness").check,
        Check::Box(false)
    );
    assert_eq!(
        smooth_row(&app, video, "AI Smoothness").check,
        Check::Box(true)
    );
    choose_smooth(&mut app, video, Some(false));
    assert!(!app.call.smoothed.contains(video));
}

#[test]
fn ai_smoothness_is_greyed_on_the_cpu_with_why() {
    let (app, _folder) = preview();
    assert!(!crate::renderer::gpu());
    let row = crate::call::popups::person::smooth_row(&app, "1", "AI Smoothness Camera");
    assert!(row.disabled);
    assert_eq!(row.subtitle.as_deref(), Some("Requires the graphics card"));
}
