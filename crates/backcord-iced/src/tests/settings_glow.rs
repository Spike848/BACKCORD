//! Glow and motion in Settings: neon, flaming buttons, speaking lights and
//! Phoenix's animations, with the window's corners and Accessibility.

use super::{
    interact, present, preview,
    settings::{open, stored, tall},
    shows, start,
};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
};

/// Appearance's neon glow: at its default as it starts, as dragged at once,
/// and kept once let go.
#[test]
fn the_neon_glow_follows_its_slider_and_is_kept() {
    // The glow is the whole process's, as the corners are.
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    assert!(present(&app, "Neon ring intensity"));
    assert_eq!(app.layout.prefs.neon_glow, None);
    let glow =
        |value, done| Message::Settings(Event::Pref(crate::settings::Pref::NeonGlow(value, done)));
    let _ = app.update(glow(80, false));
    assert_eq!(
        backcord_iced_kit::style::glow(),
        80,
        "glows as it's dragged"
    );
    assert_eq!(app.layout.prefs.neon_glow, Some(80));
    let _ = app.update(glow(80, true));
    assert_eq!(stored(&folder)["neon_glow"], 80);
    let _ = app.update(glow(0, true));
    assert_eq!(backcord_iced_kit::style::glow(), 0);
    assert_eq!(
        backcord_iced_kit::style::glow_shadow(iced::Color::WHITE, 100.0),
        iced::Shadow::default(),
        "none at 0"
    );
    let _ = app.update(glow(
        u32::from(backcord_iced_kit::style::DEFAULT_GLOW),
        true,
    ));
}

/// Themes' Flaming buttons, last in Glow and motion: off as BACKCORD
/// starts, switched on and off and kept; Glow and motion's Reset puts it
/// back off. A search finds Themes.
#[test]
fn flaming_buttons_switch_in_glow_and_motion() {
    let (mut app, folder) = preview();
    app.layout.prefs.flaming_buttons = None;
    assert!(app.ctx().flames.is_none(), "off unless turned on");
    open(&mut app, Section::Appearance);
    tall(&mut app);
    assert!(shows(&app, "Flaming buttons"));
    let top = |app: &App, label: &str| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let found = ui.find(label).unwrap_or_else(|_| panic!("{label:?}"));
        found.bounds().y
    };
    assert!(
        top(&app, "Speaking lights in profile colours") < top(&app, "Flaming buttons"),
        "under the speaking lights"
    );
    interact(&mut app, |ui| {
        ui.click("Flaming buttons").expect("the switch");
    });
    assert_eq!(app.layout.prefs.flaming_buttons, Some(true));
    assert_eq!(stored(&folder)["flaming_buttons"], true);
    assert!(app.ctx().flames.is_some());
    interact(&mut app, |ui| {
        ui.click("Flaming buttons").expect("the switch");
    });
    assert_eq!(app.layout.prefs.flaming_buttons, Some(false));
    assert_eq!(stored(&folder)["flaming_buttons"], false);
    assert_eq!(app.ctx().flames, None);
    app.layout.prefs.flaming_buttons = Some(true);
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::appearance::Event::Reset(crate::settings::appearance::Part::Glow),
    )));
    assert_eq!(
        app.layout.prefs.flaming_buttons, None,
        "Reset puts it back off"
    );
    let _ = app.update(Message::Settings(Event::Search("flaming".into())));
    assert!(present(&app, "Themes"), "a search finds it");
}

/// Performance's Data Saver: off as BACKCORD starts, kept as it's switched,
/// over the person's own choices without changing them. A search finds it.
#[test]
fn data_saver_stands_over_the_own_choices_and_gives_them_back() {
    let (mut app, folder) = preview();
    backcord_core::extras::set_original_images(true);
    assert!(!backcord_core::data_saver::on(), "off unless turned on");
    open(&mut app, Section::Performance);
    tall(&mut app);
    let animate = app.layout.prefs.animate;
    interact(&mut app, |ui| {
        ui.click("Data Saver").expect("the switch");
    });
    assert_eq!(stored(&folder)["data_saver"], true);
    assert!(backcord_core::data_saver::on());
    assert!(
        !backcord_core::extras::original_images(),
        "the viewer keeps to the proxy's copy"
    );
    assert_eq!(app.layout.prefs.animate, animate, "none of theirs changes");
    interact(&mut app, |ui| {
        ui.click("Data Saver").expect("the switch");
    });
    assert_eq!(stored(&folder)["data_saver"], false);
    assert!(!backcord_core::data_saver::on());
    assert!(backcord_core::extras::original_images(), "theirs is back");
    let _ = app.update(Message::Settings(Event::Search("traffic".into())));
    assert!(present(&app, "Data Saver"), "a search finds it");
}

/// Performance's Battery mode: decorations move at fewer frames only with it
/// on and the computer on its battery, and nothing stops.
#[test]
fn battery_mode_spares_the_battery_alone() {
    use backcord_iced_kit::widgets::sparing;
    let (mut app, folder) = preview();
    let on_battery = |app: &mut App, on| {
        let _ = app.update(Message::Shell(crate::shell::Event::Heard(
            crate::desktop::Heard::OnBattery(on),
        )));
    };
    on_battery(&mut app, true);
    assert!(!sparing(), "off unless turned on");
    open(&mut app, Section::Performance);
    tall(&mut app);
    interact(&mut app, |ui| {
        ui.click("Battery mode").expect("the switch");
    });
    assert_eq!(stored(&folder)["battery_mode"], true);
    let _ = app.sync();
    assert!(crate::pictures::battery_mode(&app));
    let plays = crate::pictures::plays(&app);
    on_battery(&mut app, false);
    assert!(!sparing(), "plugged in, it changes nothing");
    assert_eq!(crate::pictures::plays(&app), plays);
    on_battery(&mut app, true);
    assert!(sparing());
    assert_eq!(crate::pictures::plays(&app), plays, "nothing stops");
    backcord_iced_kit::widgets::set_sparing(false);
}

/// Performance's slow frames: off as BACKCORD starts, what was noted shows
/// whether they're noted now or not, and Delete deletes the file.
#[test]
fn slow_frames_are_noted_only_if_asked_and_deleted_at_once() {
    use crate::settings::usage::Event as Usage;
    use backcord_core::slow_frames::{self, Cost, Day};
    let (mut app, folder) = preview();
    open(&mut app, Section::Performance);
    tall(&mut app);
    assert!(present(&app, "SLOW FRAMES"));
    assert!(!shows(&app, "None noted when this page opened."));
    interact(&mut app, |ui| {
        ui.click("Note slow frames for a week").expect("the switch");
    });
    assert_eq!(stored(&folder)["slow_frames"], true);
    assert!(shows(&app, "None noted when this page opened."));

    let cost = Cost {
        times: 3,
        total: 120,
        worst: 60,
    };
    let day = Day {
        day: "2026-12-29".into(),
        card: slow_frames::PROCESSOR.into(),
        rate: 60,
        frames: 1_000,
        late: 5,
        worst: 60,
        causes: [("A message: Timeline".to_owned(), cost)].into(),
        ..Day::default()
    };
    let _ = app.update(Message::Settings(Event::Usage(Usage::Slow(vec![day]))));
    for words in [
        "Late: 0.5% of 1000 frames. Stuck: 0. The longest: 60 ms.",
        "The processor, 60 Hz",
        "A message (Timeline)",
        "×3, 120 ms in all, the longest 60 ms",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Note slow frames for a week").expect("the switch");
    });
    assert_eq!(stored(&folder)["slow_frames"], false);
    assert!(shows(
        &app,
        "It's off. What was noted stays until you delete it."
    ));
    assert!(shows(&app, "A message (Timeline)"));

    let file = folder.path().join(slow_frames::FILE);
    std::fs::write(&file, "{}").expect("written");
    let task = app.update(Message::Settings(Event::Usage(Usage::DeleteSlow)));
    super::bring(&mut app, task, |message| {
        matches!(message, Message::Settings(Event::Usage(Usage::Slow(_))))
    });
    assert!(!file.exists());
    assert!(!shows(&app, "A message (Timeline)"));
}

/// Themes' Phoenix animations, just above the neon rings: on as they
/// start, every kind of animation on Phoenix's timings; off, each on
/// BACKCORD's own, kept across a restart; on again, Phoenix's back. A
/// search for them finds Themes, and Performance no longer has them.
#[test]
fn phoenix_animations_start_on_and_switch_every_kinds_timing() {
    use std::time::Duration;

    use backcord_iced_kit::widgets::{
        flick,
        motion::{self, Kind},
    };
    let ms = Duration::from_millis;
    let timings = || [Kind::Popup, Kind::Screen, Kind::Wheel].map(Kind::timing);
    let (mut app, folder) = preview();
    open(&mut app, Section::Performance);
    assert!(
        !shows(&app, "Phoenix animations"),
        "no longer in Performance"
    );
    open(&mut app, Section::Appearance);
    tall(&mut app);
    assert!(shows(&app, "Phoenix animations"));
    let top = |label: &str| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let found = ui.find(label).unwrap_or_else(|_| panic!("{label:?}"));
        found.bounds().y
    };
    let (switch, neon) = (top("Phoenix animations"), top("Neon ring intensity"));
    assert!(switch < neon, "just above the neon rings: {switch} {neon}");
    assert_eq!(app.layout.prefs.phoenix_animations, None);
    assert!(motion::phoenix(), "on unless turned off");
    let phoenix = timings();
    let [popup, screen, wheel] = phoenix;
    assert_eq!(
        (popup.open, popup.close, popup.from, popup.dim_close),
        (ms(190), ms(135), 0.94, ms(135))
    );
    assert_eq!(
        (screen.open, screen.close, screen.dim_open, screen.dim_close),
        (ms(140), ms(110), ms(100), ms(90))
    );
    assert_eq!(wheel.open, ms(150));
    let hover = Kind::Hover.timing();
    assert_eq!((hover.open, hover.close), (ms(130), ms(100)));
    interact(&mut app, |ui| {
        ui.click("Phoenix animations").expect("the switch");
    });
    assert_eq!(app.layout.prefs.phoenix_animations, Some(false));
    assert_eq!(stored(&folder)["phoenix_animations"], false);
    let [popup, screen, wheel] = timings();
    assert_eq!(
        (popup.open, popup.close, popup.from, popup.dim_open),
        (
            motion::DURATION,
            motion::DURATION,
            motion::FROM,
            motion::DURATION
        )
    );
    assert_eq!(screen, popup);
    assert_eq!(wheel.open, flick::WHEEL_DURATION);
    let hover = Kind::Hover.timing();
    assert_eq!((hover.open, hover.close), (Duration::ZERO, Duration::ZERO));
    // Each window test has its own: as the restart reads the layout anew.
    motion::set_phoenix(true);
    let mut again = start(&folder, true);
    assert!(!motion::phoenix(), "kept across a restart");
    open(&mut again, Section::Appearance);
    tall(&mut again);
    interact(&mut again, |ui| {
        ui.click("Phoenix animations").expect("the switch");
    });
    assert!(motion::phoenix());
    assert_eq!(timings(), phoenix, "Phoenix's again");
    assert_eq!(stored(&folder)["phoenix_animations"], true);
    open(&mut again, Section::Account);
    let _ = again.update(Message::Settings(Event::Search("phoenix".into())));
    assert!(present(&again, "Themes"));
    assert!(!present(&again, "Performance"));
}

/// Themes' Speaking lights in profile colours, under the neon rings: off
/// unless turned on, kept under its first name, and off again with Glow
/// and motion's Reset.
#[test]
fn speaking_lights_in_profile_colours_start_off_and_are_kept() {
    use crate::settings::{Pref, ThemeEvent, appearance::Part, appearance_event};
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    tall(&mut app);
    assert!(shows(&app, "Speaking lights in profile colours"));
    assert_eq!(app.layout.prefs.avatar_glow, None, "off unless turned on");
    interact(&mut app, |ui| {
        ui.click("Speaking lights in profile colours")
            .expect("the switch");
    });
    assert_eq!(app.layout.prefs.avatar_glow, Some(true));
    assert_eq!(stored(&folder)["avatar_glow"], true);
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.avatar_glow, Some(true), "kept");
    let _ = app.update(Message::Settings(Event::Pref(Pref::AvatarGlow(false))));
    assert_eq!(app.layout.prefs.avatar_glow, Some(false));
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Glow)));
    assert_eq!(app.layout.prefs.avatar_glow, None);
    assert_eq!(stored(&folder)["avatar_glow"], serde_json::Value::Null);
}

/// Appearance's window corners keep their radius, up to 16 px, and a
/// built-in theme gives them back to Windows.
#[test]
fn the_window_corners_slider_keeps_its_radius() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    let pref = |value, done| {
        Message::Settings(Event::Pref(crate::settings::Pref::WindowCorners(
            value, done,
        )))
    };
    for (value, corners) in [(0, 0), (1, 1), (3, 3), (12, 12), (16, 16), (40, 16), (6, 6)] {
        let _ = app.update(pref(value, true));
        assert_eq!(app.layout.prefs.window_corners, Some(corners), "{value}");
    }
    assert_eq!(stored(&folder)["window_corners"], 6);
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Choose("backdoor".into()),
    ));
    assert_eq!(app.layout.prefs.window_corners, None);
    assert_eq!(stored(&folder)["window_corners"], serde_json::Value::Null);
}

/// Themes' Neon icons and text, after Flaming buttons in Glow and motion:
/// switched on and off, its strength's slider under it while it's on,
/// both kept; Reset puts it back as the theme has it; a search finds it.
#[test]
fn neon_icons_switch_and_its_intensity_in_glow_and_motion() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    assert!(present(&app, "Neon icons and text"));
    assert!(!present(&app, "Neon icon intensity"), "off at first");
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::NeonIcons(true),
    )));
    assert_eq!(stored(&folder)["neon_icons"], true);
    assert!(present(&app, "Neon icon intensity"), "its slider while on");
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::NeonIconsGlow(80, true),
    )));
    assert_eq!(crate::pictures::neon(&app.layout.prefs), 80);
    assert_eq!(stored(&folder)["neon_icons_glow"], 80);
    // Dragged or typed to 0 it's none, and let go of there it stays.
    for done in [false, true] {
        let _ = app.update(Message::Settings(Event::Pref(
            crate::settings::Pref::NeonIconsGlow(0, done),
        )));
        assert_eq!(app.layout.prefs.neon_icons_glow, Some(0));
        assert_eq!(crate::pictures::neon(&app.layout.prefs), 0);
    }
    assert_eq!(stored(&folder)["neon_icons_glow"], 0);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::NeonIcons(false),
    )));
    assert_eq!(app.layout.prefs.neon_icons, Some(false));
    assert_eq!(stored(&folder)["neon_icons"], false);
    assert_eq!(crate::pictures::neon(&app.layout.prefs), 0);
    assert!(!present(&app, "Neon icon intensity"), "no slider while off");
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::appearance::Event::Reset(crate::settings::appearance::Part::Glow),
    )));
    assert_eq!(app.layout.prefs.neon_icons, None, "Reset unsets it");
    assert_eq!(app.layout.prefs.neon_icons_glow, None);
    assert_eq!(
        crate::pictures::neon(&app.layout.prefs),
        5,
        "on again and faint, as BACKDOOR has it"
    );
    let _ = app.update(Message::Settings(Event::Search("neon icons".into())));
    assert!(present(&app, "Themes"), "a search finds it");
}

/// Themes' Avatar neon, after Neon icons and text: off unless turned on,
/// its colour (from the avatar or one) and its own intensity under it
/// while it's on, all kept; Reset puts it back; a search finds it.
#[test]
fn neon_colours_by_swatch_or_hex_kept_and_reset() {
    let (mut app, folder) = preview();
    app.layout.prefs.avatar_neon = Some(true);
    app.layout.prefs.neon_icons = Some(true);
    open(&mut app, Section::Appearance);
    let pref = |pref| Message::Settings(Event::Pref(pref));
    assert!(!present(&app, "Avatar neon colour"), "none from the avatar");
    let _ = app.update(pref(crate::settings::Pref::AvatarNeonMono(true)));
    assert!(present(&app, "Avatar neon colour") && present(&app, "Hex colour"));
    let accent = crate::theme::rgb(app.look().theme.accent);
    assert!(
        present(&app, &format!("#{accent:06X}")),
        "the accent's at first"
    );
    let _ = app.update(pref(crate::settings::Pref::AvatarNeonColour(Some(
        0xFF3B3B,
    ))));
    assert_eq!(stored(&folder)["avatar_neon_colour"], 0xFF3B3B);
    assert!(present(&app, "#FF3B3B"));
    // Typed: kept once it's a colour, shown as typed till then.
    let _ = app.update(pref(crate::settings::Pref::NeonHex(true, "#12ab3".into())));
    assert_eq!(app.layout.prefs.avatar_neon_colour, Some(0xFF3B3B));
    assert!(present(&app, "#12ab3"));
    let _ = app.update(pref(crate::settings::Pref::NeonHex(true, "#12ab34".into())));
    assert_eq!(app.layout.prefs.avatar_neon_colour, Some(0x12AB34));
    assert_eq!(stored(&folder)["avatar_neon_colour"], 0x12AB34);
    // Neon icons and text: each icon's own colours unless one is chosen.
    assert!(present(&app, "Own colours") && present(&app, "One colour"));
    assert!(!present(&app, "Neon icon colour"));
    let tint =
        |app: &crate::app::App| crate::pictures::neon_tint(&app.layout.prefs, app.look().theme);
    assert_eq!(tint(&app), None);
    let _ = app.update(pref(crate::settings::Pref::NeonIconsMono(true)));
    assert_eq!(stored(&folder)["neon_icons_mono"], true);
    assert!(present(&app, "Neon icon colour"));
    assert_eq!(tint(&app), Some(accent));
    let _ = app.update(pref(crate::settings::Pref::NeonIconsColour(Some(0x1FE8FF))));
    assert_eq!(tint(&app), Some(0x1FE8FF));
    assert_eq!(stored(&folder)["neon_icons_colour"], 0x1FE8FF);
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::appearance::Event::Reset(crate::settings::appearance::Part::Glow),
    )));
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.avatar_neon_colour,
            prefs.neon_icons_mono,
            prefs.neon_icons_colour
        ),
        (None, None, None),
        "Reset clears them"
    );
    assert!(stored(&folder)["avatar_neon_colour"].is_null());
    let _ = app.update(Message::Settings(Event::Search("neon colour".into())));
    assert!(present(&app, "Themes"), "a search finds them");
}

#[test]
fn avatar_neon_switch_its_colour_and_its_own_intensity() {
    let (mut app, folder) = preview();
    app.layout.prefs.avatar_neon = None;
    open(&mut app, Section::Appearance);
    assert!(present(&app, "Avatar neon"));
    assert!(!present(&app, "Avatar neon intensity"), "off at first");
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::AvatarNeon(true),
    )));
    assert_eq!(stored(&folder)["avatar_neon"], true);
    assert!(present(&app, "From the avatar") && present(&app, "Monochrome"));
    assert!(present(&app, "Avatar neon intensity"));
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(pref(crate::settings::Pref::AvatarNeonMono(true)));
    assert_eq!(stored(&folder)["avatar_neon_mono"], true);
    let _ = app.update(pref(crate::settings::Pref::AvatarNeonGlow(30, true)));
    assert_eq!(app.layout.prefs.avatar_neon_glow, Some(30));
    assert_eq!(stored(&folder)["avatar_neon_glow"], 30);
    for done in [false, true] {
        let _ = app.update(pref(crate::settings::Pref::AvatarNeonGlow(0, done)));
        assert_eq!(app.layout.prefs.avatar_neon_glow, Some(0), "0 is none");
    }
    assert_eq!(stored(&folder)["avatar_neon_glow"], 0);
    // Its own: the other glows keep theirs.
    assert_eq!(app.layout.prefs.neon_icons_glow, None);
    let _ = app.update(pref(crate::settings::Pref::AvatarNeon(false)));
    assert_eq!(stored(&folder)["avatar_neon"], false);
    assert!(
        !present(&app, "Avatar neon intensity"),
        "no slider while off"
    );
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::appearance::Event::Reset(crate::settings::appearance::Part::Glow),
    )));
    assert_eq!(app.layout.prefs.avatar_neon, None, "Reset puts it back off");
    assert_eq!(app.layout.prefs.avatar_neon_mono, None);
    assert_eq!(app.layout.prefs.avatar_neon_glow, None);
    let _ = app.update(Message::Settings(Event::Search("avatar neon".into())));
    assert!(present(&app, "Themes"), "a search finds it");
}

/// A dragged panel's width moves its edge by whole pixels of the screen,
/// whatever the display's scale.
#[test]
fn a_dragged_panels_width_keeps_its_edges_on_whole_pixels() {
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for wanted in [180.0_f32, 233.3, 301.7, 377.0] {
            let width = crate::sidebar::on_pixels(wanted, scale);
            let pixels = width * scale;
            assert!(
                (pixels - pixels.round()).abs() < 0.01,
                "{wanted} at {scale}: {width}"
            );
            assert!(
                (width - wanted).abs() <= 2.0,
                "{wanted} at {scale}: {width}"
            );
        }
    }
}

/// Color-blind mode and the easy-reading font are off until turned on, show
/// at once, and leave the window as it was once off again.
#[test]
fn the_safe_colours_and_the_easy_font_come_and_go() {
    use crate::settings::{Pref, accessibility::Setting};
    use backcord_iced_kit::fonts::UiFace;
    let (mut app, folder) = preview();
    open(&mut app, Section::Accessibility);
    tall(&mut app);
    assert!(shows(&app, "Color-blind mode"));
    assert!(shows(&app, "Easy-reading font"));
    let set = |setting| Message::Settings(Event::Pref(Pref::Access(setting)));
    let face = || crate::app::CHOSEN_FACE.get();
    let (plain, usual) = (app.theme.clone(), face());
    assert_ne!(usual, UiFace::Aero);
    let _ = app.update(set(Setting::ColourBlind(true)));
    assert_ne!(app.theme.live, plain.live);
    assert_ne!(app.theme.dnd, plain.dnd);
    assert_eq!(app.theme.text, plain.text, "only the telling colours");
    assert_eq!(stored(&folder)["colour_blind"], true);
    let _ = app.update(set(Setting::ColourBlind(false)));
    assert_eq!(app.theme, plain);
    let _ = app.update(set(Setting::EasyFont(true)));
    assert_eq!(face(), UiFace::Aero);
    assert_eq!(app.theme, plain);
    assert_eq!(stored(&folder)["easy_font"], true);
    let _ = app.update(set(Setting::EasyFont(false)));
    assert_eq!(face(), usual);
    crate::access::apply(&crate::layout::Prefs::default());
}

/// Accessibility's choices show at once and are kept, and Automatic keeps
/// none.
#[test]
fn accessibility_choices_show_at_once_and_are_kept() {
    use crate::settings::{Pref, accessibility::Setting};
    let (mut app, folder) = preview();
    open(&mut app, Section::Accessibility);
    tall(&mut app);
    for words in [
        "REDUCED MOTION",
        "HIGH CONTRAST",
        "ROLE COLORS",
        "Always underline links",
        "SPACE BETWEEN MESSAGE GROUPS",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let set = |setting| Message::Settings(Event::Pref(Pref::Access(setting)));
    let plain = app.theme.clone();
    let _ = app.update(set(Setting::Contrast(1)));
    assert_ne!(app.theme, plain, "the window's colours change at once");
    assert_eq!(stored(&folder)["high_contrast"], true);
    let _ = app.update(set(Setting::Contrast(0)));
    assert_eq!(app.theme, plain);
    assert!(stored(&folder)["high_contrast"].is_null(), "the system's");
    let _ = app.update(set(Setting::RoleColours(2)));
    assert_eq!(crate::access::role(Some(0xff_00_00)), None);
    assert_eq!(stored(&folder)["role_colours"], 2);
    let _ = app.update(set(Setting::GroupSpace(0)));
    assert!(crate::access::group_gap() < 18.0);
    crate::access::apply(&crate::layout::Prefs::default());
}
