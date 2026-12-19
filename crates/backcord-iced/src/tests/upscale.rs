//! Upscale's Sharpness slider and AI Upscale's strength: followed as
//! they're dragged, kept once let go, and played again by a new window.
//! Upscale and AI Upscale: one at a time, greyed on the CPU, and their rows
//! fit their menus in Italian. AI Smoothness: off by default, with either
//! Upscale or alone, greyed on the CPU, and fitting too. All three for one
//! viewing of one video only: another video's are its own, and a camera
//! turned off, a stream ended, the call left or a new window forgets them.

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
    assert_eq!(stored().upscale_sharpness, Some(140), "past 100%: clarity");
    let _ = crate::call::update(&mut app, Event::Sharpness(250, true));
    assert_eq!(
        stored().upscale_sharpness,
        Some(200),
        "no further than 200%"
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
fn upscale_and_ai_upscale_are_one_at_a_time_and_kept_while_shown() {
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
fn ai_smoothness_goes_with_either_upscale_and_is_kept_while_shown() {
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

/// In the preview's call, with Amy's stream watched and Bob's camera on.
fn watching_amy_and_bob() -> (
    crate::app::App,
    tempfile::TempDir,
    backcord_core::picture::Feed,
) {
    use backcord_core::application::Action;
    let (mut app, folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    assert!(app.client.state().voice.active(), "the preview joins");
    let camera = backcord_core::picture::Feed::new();
    let feed = camera.clone();
    super::change(&mut app, move |state| {
        let me = state.voice.participants[0].clone();
        for (id, name) in [("preview-amy", "Amy"), ("preview-bob", "Bob")] {
            let mut person = me.clone();
            person.id = id.into();
            person.person = id.into();
            person.user = name.into();
            person.local = false;
            person.streaming = id == "preview-amy";
            person.video = (id == "preview-bob").then(|| feed.clone());
            state.voice.participants.push(person);
        }
        state.voice.watching.push(amys_stream(false));
    });
    (app, folder, camera)
}

fn amys_stream(opening: bool) -> backcord_core::voice::Watching {
    backcord_core::voice::Watching {
        user: "preview-amy".into(),
        name: "Amy".into(),
        opening,
        frames: None,
        viewers: Vec::new(),
        quality: None,
        paused: false,
    }
}

/// Whether `video` has any of the three on.
fn any_on(app: &crate::app::App, video: &str) -> bool {
    app.call.upscaled.contains_key(video) || app.call.smoothed.contains(video)
}

#[test]
fn options_are_for_one_video_and_kept_wherever_it_shows() {
    use crate::{
        call::popups::person::{choose_smooth, choose_upscale, smooth_row, upscale_rows},
        controls::Check,
        upscale::Kind,
    };
    let (mut app, _folder, _camera) = watching_amy_and_bob();
    let (stream, camera) = ("stream:preview-amy", "preview-bob");
    choose_upscale(&mut app, stream, Kind::Ai, Some(true));
    choose_smooth(&mut app, stream, Some(true));
    // Bob's camera, and Amy's own camera row, start off.
    assert!(!any_on(&app, camera));
    assert_eq!(
        upscale_rows(&app, camera, ("Upscale", "AI Upscale")).map(|row| row.check),
        [Check::Box(false), Check::Box(false)]
    );
    assert_eq!(
        smooth_row(&app, camera, "AI Smoothness").check,
        Check::Box(false)
    );
    // Bob's camera's own choice leaves the stream's as it was.
    choose_upscale(&mut app, camera, Kind::Plain, Some(true));
    assert_eq!(app.call.upscaled.get(stream), Some(&Kind::Ai));
    assert!(app.call.smoothed.contains(stream));
    // The call going on, the same stream popped out and back, shown over
    // the whole window: still on.
    super::change(&mut app, |_| {});
    let _ = crate::call::update(&mut app, crate::call::Event::PopOut(stream.into()));
    assert!(app.call.popout.is_some(), "popped out");
    let _ = app.sync();
    assert_eq!(app.call.upscaled.get(stream), Some(&Kind::Ai));
    assert!(app.call.smoothed.contains(stream));
    let id = app
        .call
        .popout
        .as_ref()
        .map(|popout| popout.id)
        .expect("popped out");
    let _ = app.update(crate::app::Message::Shell(
        crate::shell::Event::CloseRequested(id),
    ));
    app.call.focus = Some(crate::call::Focus::Stream("preview-amy".into()));
    app.call.full = true;
    let _ = app.sync();
    assert_eq!(app.call.upscaled.get(stream), Some(&Kind::Ai));
    assert!(app.call.smoothed.contains(stream));
    assert_eq!(app.call.upscaled.get(camera), Some(&Kind::Plain));
}

#[test]
fn a_stream_or_camera_that_ends_starts_again_with_all_off() {
    use crate::{
        call::popups::person::{choose_smooth, choose_upscale, smooth_row, upscale_rows},
        controls::Check,
        upscale::Kind,
    };
    let (mut app, _folder, _camera) = watching_amy_and_bob();
    let (stream, camera) = ("stream:preview-amy", "preview-bob");
    choose_upscale(&mut app, stream, Kind::Plain, Some(true));
    choose_smooth(&mut app, stream, Some(true));
    choose_upscale(&mut app, camera, Kind::Ai, Some(true));
    // An open menu's rows untick as the stream ends.
    let mut rows = upscale_rows(&app, stream, ("Upscale", "AI Upscale")).to_vec();
    rows.push(smooth_row(&app, stream, "AI Smoothness"));
    app.win.menu = Some(crate::menus::Menu::new(iced::Point::ORIGIN, rows));
    super::change(&mut app, |state| state.voice.watching.clear());
    assert!(!any_on(&app, stream), "forgotten as it ends");
    let ticks: Vec<Check> = app.win.menu.as_ref().map_or_else(Vec::new, |menu| {
        menu.rows.iter().map(|row| row.check).collect()
    });
    assert_eq!(ticks, [Check::Box(false); 3]);
    assert_eq!(
        app.call.upscaled.get(camera),
        Some(&Kind::Ai),
        "Bob's is his"
    );
    // Watched again: off.
    super::change(&mut app, |state| {
        state.voice.watching.push(amys_stream(true));
    });
    assert!(!any_on(&app, stream));
    // Stopped and watched again before the window looked: a stream
    // opening again is another.
    super::change(&mut app, |state| {
        state.voice.watching[0].opening = false;
    });
    choose_smooth(&mut app, stream, Some(true));
    super::change(&mut app, |state| {
        state.voice.watching[0].opening = false;
    });
    assert!(app.call.smoothed.contains(stream), "the same stream, kept");
    super::change(&mut app, |state| {
        state.voice.watching[0] = amys_stream(true);
    });
    assert!(!any_on(&app, stream));
    // Bob's camera turned off and on again between two looks: another
    // camera, off.
    super::change(&mut app, |state| {
        if let Some(bob) = state
            .voice
            .participants
            .iter_mut()
            .find(|person| person.id == "preview-bob")
        {
            bob.video = Some(backcord_core::picture::Feed::new());
        }
    });
    assert!(!any_on(&app, camera));
    // And off.
    choose_upscale(&mut app, camera, Kind::Plain, Some(true));
    super::change(&mut app, |state| {
        for person in &mut state.voice.participants {
            person.video = None;
        }
    });
    assert!(!any_on(&app, camera));
    assert!(app.call.viewings.is_empty());
}

#[test]
fn leaving_the_call_or_a_new_window_forgets_every_choice() {
    use crate::{
        call::popups::person::{choose_smooth, choose_upscale},
        upscale::Kind,
    };
    let (mut app, folder, _camera) = watching_amy_and_bob();
    let (stream, camera) = ("stream:preview-amy", "preview-bob");
    choose_upscale(&mut app, stream, Kind::Ai, Some(true));
    choose_smooth(&mut app, camera, Some(true));
    // Not saved: a new window on the same folder has none.
    let again = super::start(&folder, true);
    assert!(again.call.upscaled.is_empty() && again.call.smoothed.is_empty());
    drop(again);
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            backcord_core::voice::Command::Leave,
        ));
    let _ = app.sync();
    assert!(!app.client.state().voice.active());
    assert!(app.call.upscaled.is_empty());
    assert!(app.call.smoothed.is_empty());
    assert!(app.call.viewings.is_empty());
}
