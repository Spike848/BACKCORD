//! Themes in Settings: a theme chosen in Appearance shows at once and is
//! kept, a custom one made, edited and deleted there, and the look each
//! built-in theme brings.

use iced::keyboard::{Key, key};

use super::{
    interact, local, present, preview,
    settings::{open, stored, tall},
    shows, start,
};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
};

#[test]
fn a_theme_chosen_in_appearance_shows_at_once_and_is_kept() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Account);
    assert!(shows(&app, "Account Info"));
    interact(&mut app, |ui| {
        ui.click("Themes").expect("the section");
    });
    assert!(shows(&app, "BACKDOOR"), "the theme's tile");
    app.themes.custom.push(light());
    assert!(app.choose_theme("custom:1"));
    interact(&mut app, |ui| {
        ui.click("BACKDOOR").expect("its tile");
    });
    assert_eq!(app.theme.id, "backdoor", "at once");
    assert_eq!(stored(&folder)["theme"], "backdoor");
    // Escape closes Settings and lets go of what it held.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!app.win.settings.is_open());
    assert_eq!(
        start(&folder, true).theme.id,
        "backdoor",
        "the next start too"
    );
}

/// Back on a built-in theme, the rest of Themes goes back to how it first
/// was, so the theme looks as it was made.
/// Discord Phoenix draws its text in Figtree; another theme takes DM Sans
/// back. Every theme draws Phoenix's icons (`icons.rs`).
#[test]
fn the_discord_theme_takes_phoenixs_face() {
    use backcord_iced_kit::fonts::UiFace;
    let (mut app, _folder) = preview();
    let face = || crate::app::CHOSEN_FACE.get();
    assert!(app.choose_theme("backdoor"));
    assert_eq!(face(), UiFace::DmSans);
    assert!(app.choose_theme("discord"));
    assert_eq!(face(), UiFace::Figtree);
    assert!(app.choose_theme("frost-blue"));
    assert_eq!(face(), UiFace::DmSans);
}

/// A color theme's tile shows its blend at once and keeps it: the chat is
/// the blend, menus stay opaque, the background picture gives way, and the
/// next start has it. Choosing a normal theme takes it off.
#[test]
fn a_color_theme_shows_through_the_window_until_a_theme_is_chosen() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, folder) = preview();
    as_installed(&mut app);
    assert!(crate::backdrop::showing(&app), "BACKDOOR's own picture");
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(11))));
    assert_eq!(app.theme.id, "backdoor", "over the theme chosen");
    assert!(crate::colour_theme::ground(&app).is_some());
    assert!(app.theme.chat.a < 0.01, "the blend is the chat's ground");
    assert!(app.theme.sidebar.a < 1.0);
    for ground in [app.theme_over.menu, app.theme_over.raised, app.theme.raised] {
        assert!(ground.a > 0.99, "opaque");
    }
    assert!(!crate::backdrop::built_in(&app.layout.prefs), "gives way");
    assert!(crate::backdrop::view(&app).is_none(), "one ground");
    assert_eq!(stored(&folder)["colour_theme"]["dark"], true);
    let again = start(&folder, true);
    assert!(again.theme.chat.a < 0.01, "the next start too");
    assert_eq!(again.theme_solid.chat, app.theme_solid.chat);
    // A light blend over a dark theme turns the text dark.
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(0))));
    assert!(!app.theme.dark);
    choose_card(&mut app, "discord");
    assert_eq!(app.layout.prefs.colour_theme, None);
    assert_eq!(stored(&folder)["colour_theme"], serde_json::Value::Null);
    assert!(crate::colour_theme::ground(&app).is_none());
    assert!((app.theme.chat.a - 1.0).abs() < f32::EPSILON);
}

/// The theme is dressed in the blend from itself each time, not from what
/// the last time made of it.
#[test]
fn a_color_theme_shown_again_is_the_same() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(12))));
    let (shown, solid) = (app.theme.clone(), app.theme_solid.clone());
    for _ in 0..3 {
        let _ = app.update(Message::Backdrop(crate::backdrop::Event::ResetMenus));
    }
    assert!(app.theme == shown && app.theme_solid == solid);
}

/// Customize your theme shows the blend being made in the whole window;
/// Back, Escape and closing Settings put back what was there, Apply keeps.
#[test]
fn customize_your_theme_previews_and_back_restores() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    let blend = |event| appearance_event(ThemeEvent::Blend(event));
    app.themes.choose(folder.path(), "backdoor");
    let before = app.theme.clone();
    let _ = app.update(blend(Blend::Open));
    assert!(shows(&app, "Surprise Me!"));
    let _ = app.update(blend(Blend::Hex("#00aa66".into())));
    let live = app.theme_solid.chat;
    let _ = app.update(blend(Blend::Amount(10)));
    assert_ne!(app.theme_solid.chat, live, "at once");
    let _ = app.update(blend(Blend::Back));
    assert!(!shows(&app, "Surprise Me!"));
    assert!(app.theme == before, "as it was");
    assert!(stored(&folder)["colour_theme"].is_null(), "nothing kept");
    // Escape is Back while it's open, and Settings stays.
    let _ = app.update(blend(Blend::Open));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(app.win.settings.is_open());
    assert!(app.theme == before);
    let _ = app.update(blend(Blend::Open));
    let _ = app.update(Message::Settings(Event::Close));
    assert!(app.theme == before, "closed without Apply");
    open(&mut app, Section::Appearance);
    let _ = app.update(blend(Blend::Open));
    let _ = app.update(blend(Blend::Dark(false)));
    let _ = app.update(blend(Blend::Apply));
    assert!(!app.theme.dark);
    assert_eq!(stored(&folder)["colour_theme"]["dark"], false);
    // The section's Reset takes it off, over the same theme.
    let _ = app.update(blend(Blend::Clear));
    assert!(app.theme == before);
}

/// Color Intensity dragged changes the window's colours at each step, and
/// lays the messages' text out again only once the drag rests.
#[test]
fn a_dragged_color_intensity_lays_text_out_once_it_rests() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    let blend = |event| appearance_event(ThemeEvent::Blend(event));
    let settles = || Message::Shell(crate::shell::Event::ThemeSettles);
    let _ = app.update(blend(Blend::Open));
    let _ = app.update(blend(Blend::Hex("#00aa66".into())));
    assert!(app.theme_moved.is_none(), "a code typed is done at once");
    let mut last = app.theme_solid.chat;
    for amount in [10, 40, 90] {
        let _ = app.update(blend(Blend::Amount(amount)));
        assert_ne!(app.theme_solid.chat, last, "{amount} at once");
        assert!(app.theme_moved.is_some(), "the text waits");
        last = app.theme_solid.chat;
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
    let _ = app.update(settles());
    assert!(app.theme_moved.is_none(), "at rest");
    assert_eq!(app.theme_solid.chat, last);
    // Back, before the drag rests, leaves nothing waiting.
    let _ = app.update(blend(Blend::Amount(20)));
    let _ = app.update(blend(Blend::Back));
    assert!(app.theme_moved.is_none());
}

/// Customize your theme is down the window's right edge, its Back and Apply
/// in sight however small the window, and what moves behind it moves.
#[test]
fn customize_your_theme_fits_a_small_window() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    assert!(!app.win.settings.get().expect("open").customizing());
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Open)));
    assert!(app.win.settings.get().expect("open").customizing());
    for words in ["Appearance", "Colors", "Controls", "Color Intensity"] {
        assert!(shows(&app, words), "{words}");
    }
    app.shell.frame = iced::Size::new(480.0, 420.0);
    crate::window_bar::fit_window(&mut app);
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let [back, apply] = ["Back", "Apply"].map(|words| super::last(&mut ui, words));
    for button in [back, apply] {
        assert!(button.y < 420.0, "{button:?}");
        assert!((480.0 - 304.0..480.0).contains(&button.x), "{button:?}");
    }
    assert!(back.x < apply.x);
}

/// An exported look carries the color theme, and an imported one shows it
/// after its picture; a background picture chosen takes it off.
#[test]
fn a_color_theme_goes_with_an_exported_look() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(3))));
    let kept = app.layout.prefs.colour_theme.clone().expect("a blend");
    let look = crate::backdrop::look_export(&app.layout.prefs);
    let read: backcord_core::theme::blend::Blend =
        serde_json::from_value(look["colour_theme"].clone()).expect("a blend");
    assert_eq!(kept, read);
    let picture = folder.path().join("backdrop.png");
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::Picked(Some(Ok(
        picture.to_string_lossy().into_owned(),
    )))));
    assert_eq!(app.layout.prefs.colour_theme, None);
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::ColourTheme(read)));
    assert_eq!(app.layout.prefs.colour_theme, Some(kept));
    assert!(app.theme.chat.a < 0.01);
}

/// What `task` tells the background.
fn told(task: iced::Task<Message>) -> Vec<crate::backdrop::Event> {
    use iced::futures::StreamExt;
    let Some(mut actions) = iced_runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let mut told = Vec::new();
        while let Some(action) = actions.next().await {
            if let iced_runtime::Action::Output(Message::Backdrop(event)) = action {
                told.push(event);
            }
        }
        told
    })
}

/// A look with a background of `bytes`, imported with the theme showing and
/// decoded: the message that has it written.
fn look_read(app: &mut crate::app::App, bytes: &[u8]) -> crate::backdrop::Event {
    use crate::backdrop::{self, base64};
    let theme = app.themes.chosen_id().to_owned();
    let look = serde_json::json!({
        "backdrop": { "type": "png", "data": base64(bytes) },
        "home_icon": { "type": "exe", "data": base64(b"no picture") },
        "backdrop_x": 20,
        "backdrop_opacity": 40,
    });
    let asked = told(backdrop::look_import(&theme, look)).remove(0);
    told(backdrop::update(app, asked)).remove(0)
}

/// Importing a theme with its background decoded and wrote the picture on
/// the window's thread: a large one froze the window.
#[test]
fn an_imported_looks_pictures_are_written_off_the_windows_thread() {
    use crate::backdrop::{self, Event as Backdrop};
    let (mut app, folder) = preview();
    let picture = folder.path().join("backdrop.png");
    let read = look_read(&mut app, b"cat");
    let writing = backdrop::update(&mut app, read);
    assert!(!picture.exists(), "not there and then");
    let placed = told(writing).remove(0);
    assert!(!picture.exists(), "not before it's known to be the newest");
    let shown = told(backdrop::update(&mut app, placed));
    assert_eq!(std::fs::read(&picture).expect("there"), b"cat");
    assert!(!folder.path().join("home-icon.exe").exists());
    assert_eq!(late_files(folder.path()), 0);
    assert_eq!(shown.len(), 3);
    let has = |wanted: fn(&Backdrop) -> bool| shown.iter().any(wanted);
    assert!(has(|event| matches!(event, Backdrop::Picked(Some(Ok(_))))));
    assert!(has(|event| matches!(
        event,
        Backdrop::Focus(Some(20), None)
    )));
    assert!(has(|event| matches!(event, Backdrop::Opacity(40, true))));
}

/// A large import still being read took the place of what was chosen since:
/// a theme, or a background.
#[test]
fn a_choice_made_since_wins_over_a_late_import() {
    use crate::{
        backdrop::{self, Event as Backdrop},
        settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend},
    };
    let (mut app, folder) = preview();
    // A theme is chosen in Settings, which take no choice while closed.
    open(&mut app, Section::Appearance);
    let picture = folder.path().join("backdrop.png");
    // Another theme.
    let read = look_read(&mut app, b"late");
    let other = match app.themes.chosen_id() {
        "discord" => "backdoor",
        _ => "discord",
    };
    let _ = app.update(appearance_event(ThemeEvent::Choose(other.into())));
    assert_eq!(app.themes.chosen_id(), other);
    assert!(told(backdrop::update(&mut app, read)).is_empty());
    // A color theme over the same one.
    let read = look_read(&mut app, b"late");
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(3))));
    assert!(app.layout.prefs.colour_theme.is_some());
    assert!(told(backdrop::update(&mut app, read)).is_empty());
    assert!(!picture.exists());
    // A background, while the import's was about to be written.
    let picked = || Backdrop::Picked(Some(Ok(picture.to_string_lossy().into_owned())));
    let _ = backdrop::update(&mut app, picked());
    let read = look_read(&mut app, b"late");
    let writing = backdrop::update(&mut app, read);
    std::fs::write(&picture, b"chosen").expect("the picture");
    let _ = backdrop::update(&mut app, picked());
    let placed = told(writing).remove(0);
    assert!(told(backdrop::update(&mut app, placed)).is_empty());
    assert_eq!(std::fs::read(&picture).expect("there"), b"chosen");
}

/// How many pictures of an imported look wait in `root` to take their place.
fn late_files(root: &std::path::Path) -> usize {
    std::fs::read_dir(root)
        .expect("the folder")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("look-"))
        .count()
}

/// What's chosen while an import's picture is being written stays, with the
/// background it had: the import had put its own there by then, so a DM icon
/// reset meanwhile left the background naming a file that was gone.
#[test]
fn a_choice_made_as_an_import_is_written_keeps_its_background() {
    use crate::{
        backdrop::{self, Event as Backdrop},
        settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend},
    };
    let (mut app, folder) = preview();
    // A color theme is chosen in Settings, which take no choice while closed.
    open(&mut app, Section::Appearance);
    let root = folder.path();
    let written = |app: &mut App, bytes: &[u8]| {
        let read = look_read(app, bytes);
        let placed = told(backdrop::update(app, read)).remove(0);
        assert_eq!(late_files(root), 1, "written beside");
        placed
    };
    let mine = root.join("backdrop.jpg");
    std::fs::write(&mine, b"mine").expect("a picture");
    let picked = Backdrop::Picked(Some(Ok(mine.to_string_lossy().into_owned())));
    let _ = backdrop::update(&mut app, picked);
    let keeps = |app: &App, file: &std::path::Path, bytes: &[u8]| {
        let named = app.layout.prefs.backdrop.as_deref().expect("a background");
        assert_eq!(std::path::Path::new(named), file);
        assert_eq!(std::fs::read(file).expect("there"), bytes);
        assert_eq!(late_files(root), 0, "nothing left over");
    };
    // The DM home's icon put back.
    let placed = written(&mut app, b"late");
    let _ = backdrop::update(&mut app, Backdrop::ResetIcon);
    assert!(told(backdrop::update(&mut app, placed)).is_empty());
    keeps(&app, &mine, b"mine");
    // A color theme.
    let placed = written(&mut app, b"late");
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(3))));
    assert!(told(backdrop::update(&mut app, placed)).is_empty());
    assert!(app.layout.prefs.colour_theme.is_some());
    keeps(&app, &mine, b"mine");
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Clear)));
    assert!(app.layout.prefs.colour_theme.is_none());
    // Another import, which is the one that shows.
    let placed = written(&mut app, b"first");
    let read = look_read(&mut app, b"second");
    assert!(told(backdrop::update(&mut app, placed)).is_empty());
    keeps(&app, &mine, b"mine");
    let placed = told(backdrop::update(&mut app, read)).remove(0);
    for event in told(backdrop::update(&mut app, placed)) {
        let _ = backdrop::update(&mut app, event);
    }
    keeps(&app, &root.join("backdrop.png"), b"second");
    assert!(!mine.exists(), "the one before went");
    // Another theme.
    let placed = written(&mut app, b"late");
    app.themes.custom.push(light());
    assert!(app.choose_theme("custom:1"));
    assert!(told(backdrop::update(&mut app, placed)).is_empty());
    assert_eq!(late_files(root), 0);
}

/// Themes lists Discord's four looks apart from the others.
#[test]
fn discords_themes_have_a_section_of_their_own() {
    let (mut app, _folder) = preview();
    tall(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Appearance)));
    for words in [
        "Default Discord themes",
        "Color themes",
        "Discord Onyx",
        "BACKDOOR",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // Each theme is a choice Tab reaches, and so is every part's colour.
    for words in ["Discord Onyx", "BACKDOOR", "More options"] {
        assert!(super::tabs_to(&app, words), "Tab reaches {words}");
    }
}

/// Black Glass is chosen as any theme; in a window not made see-through
/// (the tests', as on Linux) it's its palette, opaque, and Appearance asks
/// for no restart.
#[test]
fn black_glass_in_a_solid_window_is_opaque() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("black-glass"));
    assert_eq!(app.themes.chosen_id(), "black-glass");
    let shown = crate::themes::theme("black-glass", &backcord_core::theme::BLACK_GLASS);
    for (ground, was) in [(app.theme.chat, shown.chat), (app.theme.rail, shown.rail)] {
        assert_eq!(ground, was);
        assert!((ground.a - 1.0).abs() < f32::EPSILON);
    }
    assert_eq!(crate::look_extras::clear_ground(&app), None);
    open(&mut app, Section::Appearance);
    assert!(!shows(
        &app,
        "Black Glass lets your desktop show through once BACKCORD restarts; until then it's drawn solid."
    ));
}

/// While Black Glass is the theme, Appearance has its glass opacity,
/// held to 5-95 %, and its blur, 0-100, both kept; another theme hasn't
/// them.
#[test]
fn black_glass_has_its_opacity_and_blur_in_appearance() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    assert!(!shows(&app, "Glass opacity"));
    assert!(app.choose_theme("black-glass"));
    assert!(shows(&app, "Glass opacity"));
    assert!(shows(&app, "Glass blur"));
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(pref(crate::settings::Pref::GlassOpacity(100, true)));
    assert_eq!(app.layout.prefs.glass_opacity, Some(95));
    // The first digit typed of "30" stays as it is, drawn at the least: put
    // to 5, the field lost it, and "0" made "50". Kept or not, as it's typed.
    for kept in [false, true] {
        let _ = app.update(pref(crate::settings::Pref::GlassOpacity(3, kept)));
        assert_eq!(app.layout.prefs.glass_opacity, Some(3));
        assert_eq!(crate::look_extras::glass_opacity(&app.layout.prefs), 5);
    }
    let _ = app.update(pref(crate::settings::Pref::GlassOpacity(60, true)));
    let _ = app.update(pref(crate::settings::Pref::GlassBlur(140, false)));
    assert_eq!(app.layout.prefs.glass_blur, Some(100), "as it's dragged");
    let _ = app.update(pref(crate::settings::Pref::GlassBlur(30, true)));
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!((kept.glass_opacity, kept.glass_blur), (Some(60), Some(30)));
    assert!(app.choose_theme("backdoor"));
    assert!(!shows(&app, "Glass opacity"));
}

#[test]
fn a_built_in_theme_brings_the_rest_of_themes_back() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    app.themes.custom.push(light());
    assert!(app.choose_theme("custom:1"));
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(pref(crate::settings::Pref::Corners(150, true)));
    let _ = app.update(pref(crate::settings::Pref::IslandGlow(90, true)));
    app.layout.prefs.menu_opacity = Some(30);
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Choose("backdoor".into()),
    ));
    assert_eq!(app.theme.id, "backdoor");
    assert_eq!(app.layout.prefs.corners, None);
    assert_eq!(app.layout.prefs.island_glow, None);
    assert_eq!(stored(&folder)["corners"], serde_json::Value::Null);
    // The background's part comes as its own message.
    let _ = app.update(crate::backdrop::reset_look());
    assert_eq!(app.layout.prefs.menu_opacity, None);
    assert_eq!(stored(&folder)["menu_opacity"], serde_json::Value::Null);
    assert_eq!(app.theme.id, "backdoor", "the theme stays");
    // A theme with a look of its own sets it: Inferno Red's neon, with
    // round corners and avatars as every built-in theme has them.
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Choose("inferno-red".into()),
    ));
    assert_eq!(app.theme.id, "inferno-red");
    let prefs = &app.layout.prefs;
    assert_eq!(
        (prefs.corners, prefs.round, prefs.neon_glow),
        (None, None, Some(65))
    );
    assert_eq!(backcord_iced_kit::renderer::corner(8.0, 100.0), 8.0);
    assert_eq!(backcord_iced_kit::renderer::rounds(), 100);
    let layout = stored(&folder);
    assert_eq!(
        (&layout["corners"], &layout["round"]),
        (&serde_json::Value::Null, &serde_json::Value::Null)
    );
    assert_eq!(layout["neon_glow"], 65);
    // Back on one with BACKCORD's look, the sliders go back to theirs.
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Choose("discord".into()),
    ));
    let prefs = &app.layout.prefs;
    assert_eq!(
        (prefs.corners, prefs.round, prefs.neon_glow),
        (None, None, None)
    );
}

/// The settings `start` turned off for the older tests, never set again,
/// as a fresh install has them, and BACKDOOR's background made; Settings
/// open on Themes.
fn as_installed(app: &mut App) {
    open(app, Section::Appearance);
    let prefs = &mut app.layout.prefs;
    prefs.flaming_buttons = None;
    prefs.neon_icons = None;
    prefs.avatar_neon = None;
    prefs.backdrop_off = None;
    crate::backdrop::make_now(app);
}

/// A built-in theme's card pressed, with the background's part of it.
fn choose_card(app: &mut App, id: &str) {
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Choose(id.into()),
    ));
    let _ = app.update(crate::backdrop::reset_look());
}

/// A fresh install shows BACKDOOR with its own background, faint neon
/// icons and strong rings, and no fire or avatar neon.
#[test]
fn a_fresh_install_shows_backdoors_whole_look() {
    let folder = tempfile::tempdir().expect("a folder");
    let fresh = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!(crate::pictures::neon(&fresh), 5);
    assert_eq!(fresh.ring_glow(), 75);
    assert!(crate::backdrop::built_in(&fresh));
    let (mut app, _folder) = preview();
    as_installed(&mut app);
    assert_eq!(crate::backdrop::built_in_shown(&app), Some(10));
    assert!(
        app.theme.chat.a < 0.01,
        "the picture shows through the chat"
    );
    assert!(app.ctx().flames.is_none(), "no fire");
    assert_eq!(app.layout.prefs.avatar_neon, None);
}

/// What a person turned off or removed stays so under BACKDOOR, after a
/// restart too, until its card or a Reset brings its look back.
#[test]
fn backdoors_look_removed_stays_away_until_asked_back() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, folder) = preview();
    as_installed(&mut app);
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(pref(crate::settings::Pref::NeonIcons(false)));
    let _ = app.update(pref(crate::settings::Pref::NeonGlow(20, true)));
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::Remove));
    assert!(!crate::backdrop::showing(&app));
    assert_eq!(stored(&folder)["backdrop_off"], true);
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert!(!crate::backdrop::built_in(&kept), "removed for good");
    assert_eq!(crate::pictures::neon(&kept), 0, "off for good");
    assert_eq!(kept.ring_glow(), 20);
    // The background's Reset brings it back, and only it.
    assert!(!crate::backdrop::background_unset(&app.layout.prefs));
    let _ = app.update(crate::backdrop::reset_background());
    assert!(crate::backdrop::built_in(&app.layout.prefs));
    assert!(crate::backdrop::background_unset(&app.layout.prefs));
    assert_eq!(crate::pictures::neon(&app.layout.prefs), 0);
    // The card brings all of it.
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::Remove));
    choose_card(&mut app, "backdoor");
    assert!(crate::backdrop::built_in(&app.layout.prefs));
    assert_eq!(crate::pictures::neon(&app.layout.prefs), 5);
    assert_eq!(app.layout.prefs.ring_glow(), 75);
    assert_eq!(backcord_iced_kit::style::glow(), 75);
}

/// Another theme shows nothing of BACKDOOR's look, chosen by its card or
/// not; back on BACKDOOR, it's there again.
#[test]
fn another_theme_has_nothing_of_backdoors_look() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder) = preview();
    app.themes.custom.push(light());
    let bare = |app: &App| {
        assert!(!crate::backdrop::showing(app));
        assert!((app.theme.chat.a - 1.0).abs() < f32::EPSILON);
        assert_eq!(crate::pictures::neon(&app.layout.prefs), 0);
    };
    as_installed(&mut app);
    choose_card(&mut app, "discord");
    bare(&app);
    assert_eq!(
        backcord_iced_kit::style::glow(),
        backcord_iced_kit::style::DEFAULT_GLOW
    );
    assert!(app.choose_theme("backdoor"));
    crate::backdrop::make_now(&mut app);
    assert_eq!(crate::backdrop::built_in_shown(&app), Some(10));
    assert_eq!(backcord_iced_kit::style::glow(), 75);
    assert!(app.choose_theme("custom:1"), "one made before");
    bare(&app);
    assert_eq!(app.layout.prefs.neon_icons, None, "nothing written");
}

/// A colour of BACKDOOR changed makes a copy of the person's own, which
/// keeps the look it was made in.
#[test]
fn a_copy_of_backdoor_keeps_its_look() {
    use crate::settings::{ThemeEvent, appearance_event};
    let (mut app, folder) = preview();
    as_installed(&mut app);
    let accent = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "accent")
        .expect("accent");
    let _ = app.update(appearance_event(ThemeEvent::QuickPick(Some(accent))));
    let _ = app.update(appearance_event(ThemeEvent::QuickHsv([0.3, 0.5, 0.5])));
    assert!(app.theme.id.starts_with("custom:"), "{}", app.theme.id);
    assert_eq!(crate::pictures::neon(&app.layout.prefs), 5);
    assert_eq!(app.layout.prefs.ring_glow(), 75);
    let kept = stored(&folder);
    assert_eq!(kept["neon_icons"], true);
    assert_eq!(kept["neon_glow"], 75);
    assert_eq!(kept["backdrop_opacity"], 10);
}

/// A light theme of the person's own, as the tests' only light one.
fn light() -> backcord_core::theme::Custom {
    use backcord_core::theme::{BACKDOOR, Colour, Custom, Theme};
    Custom {
        id: "custom:1".into(),
        name: "Paper".into(),
        base: "backdoor",
        theme: Theme {
            dark: false,
            chat: Colour::rgb(0xffffff),
            text: Colour::rgb(0x202020),
            ..BACKDOOR
        },
    }
}

#[test]
fn a_custom_theme_is_made_edited_and_deleted_in_appearance() {
    use crate::settings::appearance_event as theme;
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    interact(&mut app, |ui| {
        ui.click("New theme").expect("New theme");
    });
    assert!(shows(&app, "NEW THEME") && shows(&app, "START FROM"));
    // Each colour by the part of the window it paints, with a line on
    // where it shows; `avatar`, which nothing paints, isn't among them.
    for words in [
        "SERVER LIST",
        "CHANNEL LIST",
        "CODE IN MESSAGES",
        "Channel list background",
        "Messages that mention you",
        "Shade behind dialogs",
        "Behind the messages, the member list and dialogs.",
    ] {
        assert!(present(&app, words), "{words}");
    }
    assert!(!present(&app, "avatar") && !present(&app, "raised"));
    // Changing the channel list's colour shows a channel list, not the
    // whole window.
    let sidebar = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "sidebar")
        .expect("sidebar");
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        sidebar,
        "#223344".into(),
    )));
    assert!(present(&app, "PREVIEW") && present(&app, "BACKCORD Lab"));
    assert!(!present(&app, "Pinned Messages"));
    // A colour typed shows at once; one that isn't a colour says so.
    let chat = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "chat")
        .expect("chat");
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        chat,
        "#102030".into(),
    )));
    assert_eq!(app.theme.chat, crate::style::hex(0x102030));
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        chat,
        "#1020".into(),
    )));
    assert!(shows(&app, "Not a colour"));
    assert_eq!(
        app.theme.chat,
        crate::style::hex(0x102030),
        "the last good one"
    );
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        chat,
        "#203040".into(),
    )));
    // A text too near its grounds says so, and one press mends it.
    let muted = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "muted")
        .expect("muted");
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        muted,
        "#203040".into(),
    )));
    assert!(present(&app, "Make it readable"));
    let _ = app.update(theme(crate::settings::ThemeEvent::Readable(muted)));
    assert_ne!(app.theme.muted, app.theme.chat);
    assert!(crate::theme::contrast(app.theme.muted, app.theme.chat) >= crate::theme::READS);
    let _ = app.update(theme(crate::settings::ThemeEvent::Name("Harbour".into())));
    interact(&mut app, |ui| {
        ui.click("Save").expect("Save");
    });
    assert_eq!(app.theme.id, "custom:1", "chosen once saved");
    let layout = stored(&folder);
    assert_eq!(layout["theme"], "custom:1");
    assert_eq!(layout["custom_themes"][0]["name"], "Harbour");
    assert_eq!(layout["custom_themes"][0]["colours"]["chat"], "#203040");
    assert!(shows(&app, "Harbour"), "among the tiles");
    // Edited, then cancelled: the theme from before comes back.
    let _ = app.update(theme(crate::settings::ThemeEvent::Edit("custom:1".into())));
    assert!(shows(&app, "EDIT THEME"));
    let _ = app.update(theme(crate::settings::ThemeEvent::Colour(
        chat,
        "#ffffff".into(),
    )));
    assert_eq!(app.theme.chat, crate::style::hex(0xffffff));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert_eq!(app.theme.chat, crate::style::hex(0x203040));
    // Deleted, asked once more: the chosen theme goes, and BACKDOOR shows.
    let _ = app.update(theme(crate::settings::ThemeEvent::Edit("custom:1".into())));
    interact(&mut app, |ui| {
        ui.click("Delete theme").expect("Delete theme");
    });
    assert!(shows(&app, "Delete it for good"));
    interact(&mut app, |ui| {
        ui.click("Delete it for good").expect("Delete it for good");
    });
    assert_eq!(app.theme.id, "backdoor", "the default");
    assert_eq!(stored(&folder)["custom_themes"], serde_json::json!([]));
}

#[test]
fn closing_settings_lets_go_of_an_edited_theme() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    interact(&mut app, |ui| {
        ui.click("New theme").expect("New theme");
    });
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::Dark(false),
    ));
    assert!(!app.theme.dark, "shown while edited");
    let _ = app.update(Message::Settings(Event::Close));
    assert!(!app.win.settings.is_open());
    assert_eq!(app.theme.id, "backdoor", "the theme from before");
}

/// Themes: its sections with their titles, the rarer settings folded
/// under More options, the preview of only what a slider changes while
/// it's moved and a moment after, and each section's Reset putting its
/// own settings back, and only those.
#[test]
fn themes_sections_fold_and_reset_on_their_own() {
    use crate::settings::{
        Pref, ThemeEvent,
        appearance::{MORE_COLOURS, Part},
        appearance_event,
    };
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    for title in [
        "Theme",
        "Colours",
        "Shapes and rounding",
        "Transparency and blur",
        "Background",
        "Glow and motion",
        "Window",
    ] {
        assert!(present(&app, title), "{title}");
    }
    assert!(!present(&app, "PREVIEW"), "only while something changes");
    assert!(present(&app, "Main colour"));
    assert!(present(&app, "Channel list background"));
    assert!(
        !present(&app, "Side panels and Settings"),
        "under More options"
    );
    let _ = app.update(appearance_event(ThemeEvent::More(MORE_COLOURS)));
    assert!(present(&app, "Side panels and Settings"));
    assert!(present(&app, "Fewer options"));
    let pref = |pref| Message::Settings(Event::Pref(pref));
    // Moving Menu opacity shows a menu over messages, and only that,
    // until a beat after it last moved.
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::MenuOpacity(
        70, false,
    )));
    assert!(present(&app, "PREVIEW") && present(&app, "Copy Text"));
    assert!(!present(&app, "BACKCORD Lab"), "not the channel list");
    let _ = app.update(appearance_event(ThemeEvent::Linger));
    assert!(present(&app, "PREVIEW"), "still lingering");
    if let Some(settings) = app.win.settings.get_mut()
        && let Some((_, since)) = settings.glimpse.as_mut()
    {
        *since -= crate::settings::LINGER;
    }
    let _ = app.update(appearance_event(ThemeEvent::Linger));
    assert!(!present(&app, "PREVIEW"), "gone once still");
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::MenuOpacity(
        100, true,
    )));
    let _ = app.update(appearance_event(ThemeEvent::Linger));
    // Shapes: both roundnesses, as dragged and kept, back to BACKCORD's.
    let _ = app.update(pref(Pref::Corners(150, true)));
    let _ = app.update(pref(Pref::Round(40, false)));
    assert_eq!(backcord_iced_kit::renderer::rounds(), 40, "as it's dragged");
    let _ = app.update(pref(Pref::Round(40, true)));
    let _ = app.update(pref(Pref::NeonGlow(80, true)));
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Shapes)));
    let prefs = &app.layout.prefs;
    assert_eq!((prefs.corners, prefs.round), (None, None));
    assert_eq!(backcord_iced_kit::renderer::rounds(), 100);
    assert_eq!(backcord_iced_kit::renderer::corner(8.0, 100.0), 8.0);
    assert_eq!(prefs.neon_glow, Some(80), "another section's stays");
    let layout = stored(&folder);
    assert_eq!(
        (&layout["corners"], &layout["round"]),
        (&serde_json::Value::Null, &serde_json::Value::Null)
    );
    // Glow and motion: the theme's own neon, Phoenix's animations on.
    use backcord_iced_kit::widgets::motion::Kind;
    let menu = || Kind::Menu.timing().open;
    let _ = app.update(pref(Pref::MenuMotion(true)));
    assert!(!menu().is_zero());
    let _ = app.update(pref(Pref::MenuMotion(false)));
    assert!(menu().is_zero(), "menus open at once");
    assert_eq!(stored(&folder)["menu_motion"], false);
    let _ = app.update(pref(Pref::PhoenixAnimations(false)));
    let popup = || Kind::Popup.timing().open;
    let own = popup();
    let _ = app.update(pref(Pref::MotionSpeed(0)));
    assert!(popup() > own, "Calm takes longer");
    let _ = app.update(pref(Pref::MotionSpeed(2)));
    assert!(popup() < own, "Quick takes less");
    assert_eq!(stored(&folder)["motion_speed"], 2);
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Glow)));
    assert_eq!(app.layout.prefs.motion_speed, None);
    let speed = backcord_iced_kit::widgets::motion::speed();
    assert_eq!(speed, backcord_iced_kit::widgets::motion::Speed::Normal);
    assert!(!menu().is_zero() && app.layout.prefs.menu_motion.is_none());
    assert_eq!(app.layout.prefs.neon_glow, None);
    assert_eq!(app.layout.prefs.phoenix_animations, None);
    assert!(backcord_iced_kit::widgets::motion::phoenix());
    assert_eq!(backcord_iced_kit::style::glow(), 75, "BACKDOOR's own");
    // Window: the island's look; whether it shows stays.
    let _ = app.update(pref(Pref::Island(true)));
    let _ = app.update(pref(Pref::IslandGlow(90, true)));
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Window)));
    assert_eq!(app.layout.prefs.island_glow, None);
    assert_eq!(app.layout.prefs.island, Some(true));
    assert_eq!(stored(&folder)["island_glow"], serde_json::Value::Null);
    // Transparency and blur, the backdrop's.
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::MenuOpacity(
        40, true,
    )));
    let _ = app.update(Message::Backdrop(crate::backdrop::Event::ProfileBlur(
        30, true,
    )));
    assert_eq!(stored(&folder)["menu_opacity"], 40);
    let _ = app.update(crate::backdrop::reset_menus());
    assert_eq!(
        (app.layout.prefs.menu_opacity, app.layout.prefs.profile_blur),
        (None, None)
    );
    assert_eq!(stored(&folder)["menu_opacity"], serde_json::Value::Null);
    // Colours: a colour changed copies BACKDOOR as the person's own;
    // Reset shows BACKDOOR again and keeps the copy.
    let accent = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "accent")
        .expect("accent");
    let _ = app.update(appearance_event(ThemeEvent::QuickPick(Some(accent))));
    let _ = app.update(appearance_event(ThemeEvent::QuickHsv([0.3, 0.5, 0.5])));
    assert!(app.theme.id.starts_with("custom:"), "{}", app.theme.id);
    // The main colour's preview: buttons and switches, not a call.
    assert!(present(&app, "PREVIEW") && present(&app, "Save"));
    assert!(!present(&app, "Pinned Messages"));
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Colours)));
    assert_eq!(app.theme.id, "backdoor");
    assert_eq!(app.themes.custom.len(), 1, "the copy stays");
}

#[test]
fn a_theme_switch_lays_the_timelines_text_out_in_the_new_inks() {
    use backcord_core::chat::{ChatMessage, Notice, NoticeKind};
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(ChatMessage {
            item: "n0".into(),
            author: "Ann".into(),
            time: "12:01".into(),
            notice: Some(Notice {
                kind: NoticeKind::Pinned(Some("m1".into())),
                text: String::new(),
            }),
            ..Default::default()
        })]);
    });
    let ink = |app: &crate::app::App| {
        app.timeline.looks[0].body.parts[0]
            .runs
            .iter()
            .find(|run| run.text.contains("Ann"))
            .and_then(|run| run.color)
    };
    assert_eq!(ink(&app), Some(crate::theme::rgb(app.theme.text)));
    app.themes.custom.push(light());
    assert!(app.choose_theme("custom:1"), "a light theme");
    let _ = app.sync();
    assert_eq!(
        ink(&app),
        Some(crate::theme::rgb(app.theme.text)),
        "the author's name in the light theme's ink"
    );
}

#[test]
fn the_theme_command_switches_the_colours_and_keeps_the_choice() {
    let (mut app, folder) = preview();
    assert_eq!(app.theme.id, "backdoor", "the default");
    app.themes.custom.push(light());
    let _ = app.update(Message::Control("theme custom:1".into()));
    assert_eq!(app.theme.id, "custom:1");
    assert!(!app.theme.dark);
    assert_eq!(app.theme().palette().background, app.theme.chat);
    let layout: serde_json::Value = serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON");
    assert_eq!(layout["theme"], "custom:1");
    // A theme BACKCORD doesn't have changes nothing.
    let _ = app.update(Message::Control("theme gone".into()));
    assert_eq!(app.theme.id, "custom:1");
}

#[test]
fn a_custom_theme_in_the_layout_shows_from_the_start() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    std::fs::write(
        folder.path().join("layout.json"),
        r##"{"theme": "custom:1", "custom_themes": [{"id": "custom:1", "name": "Plum",
            "base": "backdoor", "colours": {"chat": "#2a1a3a", "accent": "#c04080"}}]}"##,
    )
    .expect("the layout");
    let app = start(&folder, true);
    assert_eq!(app.theme.id, "custom:1");
    assert_eq!(app.theme.chat, crate::style::hex(0x2a1a3a));
    assert_eq!(app.theme.accent, crate::style::hex(0xc04080));
    assert_eq!(app.theme.selection.a, 0.35, "worked out from its accent");
}

/// Each theme made after BACKCORD Spark's presets shows its own logo on the
/// DM home and wherever BACKCORD's shows; Discord Phoenix has its own on the
/// DM home only, BACKDOOR BACKCORD's. A DM icon of the person's own wins.
#[test]
fn each_spark_theme_shows_its_own_logo() {
    use crate::rail::{app_logo, home_face, home_logo, theme_logo};
    let id = |handle: Option<iced::advanced::image::Handle>| handle.expect("a logo").id();
    let backcord = id(home_logo(40));
    let spark = [
        "inferno-red",
        "cyberpunk-purple",
        "premium-gold",
        "frost-blue",
    ];
    let mut seen = std::collections::HashSet::from([backcord]);
    for theme in spark {
        let own = id(theme_logo(theme, 40));
        assert!(seen.insert(own), "{theme} has a logo of its own");
        assert_eq!(
            id(app_logo(theme, 40)),
            own,
            "{theme} shows it as BACKCORD's"
        );
    }
    assert_ne!(id(theme_logo("discord", 40)), backcord);
    assert_eq!(id(app_logo("discord", 40)), backcord);
    assert_eq!(id(theme_logo("backdoor", 40)), backcord);
    assert_eq!(id(app_logo("custom:1", 40)), backcord);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("home-icon.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]))
        .save(&file)
        .unwrap();
    let prefs = crate::layout::Prefs {
        home_icon: Some(file.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mine = id(home_face(&prefs, "inferno-red", 40));
    assert_ne!(
        mine,
        id(theme_logo("inferno-red", 40)),
        "the person's own wins"
    );
    // Made ready off the window's thread, then another chosen under the same
    // name: the one drawn is the file's.
    let pixel = |shown: Option<iced::advanced::image::Handle>| match shown {
        Some(iced::advanced::image::Handle::Rgba { pixels, .. }) => pixels[..4].to_vec(),
        _ => panic!("a picture"),
    };
    let path = file.to_string_lossy().into_owned();
    crate::rail::read_home_icon(&path);
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 200, 200, 255]))
        .save(&file)
        .unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
    crate::rail::forget_home_icon();
    assert_eq!(
        pixel(home_face(&prefs, "inferno-red", 40)),
        [200, 200, 200, 255]
    );
    crate::rail::read_home_icon(&path);
    crate::rail::forget_home_icon();
    assert_eq!(
        pixel(home_face(&prefs, "inferno-red", 40)),
        [200, 200, 200, 255]
    );
}

/// Every built-in theme's line about it, in English and in Italian, fits
/// the lines its card has room for in the narrowest card, so none is cut
/// or spills past the card's border.
#[test]
fn each_built_in_themes_description_fits_its_card() {
    use crate::settings::appearance::{DESCRIPTION_LINE, DESCRIPTION_LINES, DESCRIPTION_WIDTH};
    let italian: std::collections::HashMap<&str, &str> =
        include_str!("../../../backcord-iced-kit/src/i18n.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
    for built_in in backcord_core::theme::BUILT_IN {
        let translated = italian
            .get(built_in.description)
            .unwrap_or_else(|| panic!("{:?} has an Italian line", built_in.name));
        for words in [built_in.description, translated] {
            let view: iced::Element<'_, ()> = iced::widget::container(
                iced::widget::text(words)
                    .size(11)
                    .line_height(iced::Pixels(DESCRIPTION_LINE))
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            )
            .width(DESCRIPTION_WIDTH)
            .into();
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(400.0, 400.0),
                view,
            );
            let mut height = None;
            let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
                if let iced_test::selector::Candidate::Text {
                    content, bounds, ..
                } = candidate
                    && content == words
                {
                    height = Some(bounds.height);
                }
                None::<()>
            });
            let height = height.expect("the words are laid out");
            assert!(
                height <= DESCRIPTION_LINE * DESCRIPTION_LINES + 0.5,
                "{words:?} takes {height} px, more than its card's {} lines",
                DESCRIPTION_LINES
            );
        }
    }
}

/// Themes' Icons: a picture chosen for an icon is kept, listed first with
/// its Reset, drawn in the icon's place, and Reset puts the icon back.
#[test]
fn themes_icons_take_a_preset_and_list_more_on_demand() {
    use backcord_iced_kit::icons::{Icon, Pack, pack};
    let (mut app, folder) = preview();
    let listed = |app: &App| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(800.0, 9000.0),
            iced::widget::column(crate::icon_skins::settings(app.ctx())),
        );
        let mut found = |name: &str| ui.find(name).is_ok();
        (
            found("Heart"),
            found("FileVideo"),
            found(&format!("Show more ({})", Icon::ALL.len() - 24)),
            found("Show less"),
            found("8-bit"),
        )
    };
    // The first icons, the rest behind Show more; the presets on top.
    assert_eq!(listed(&app), (true, false, true, false, true));
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::ShowAll(true)));
    assert_eq!(listed(&app), (true, true, false, true, true));
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::ShowAll(false)));
    // A search looks among them all.
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Search(
        "filevid".into(),
    )));
    assert_eq!(listed(&app), (false, true, false, false, true));
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Search(
        String::new(),
    )));
    // The 8-bit preset draws every icon and is kept; the default puts
    // them back.
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Pack(
        "8bit".into(),
    )));
    let chosen = pack();
    let kept = stored(&folder)["icon_pack"].clone();
    if let Ok(snaps) = std::env::var("BACKCORD_FREE_LAYOUT_SNAPS") {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(700.0, 1100.0),
            iced::widget::column(crate::icon_skins::settings(app.ctx())),
        );
        let (width, height, rgba) = super::drawn(&mut ui);
        image::RgbaImage::from_raw(width, height, rgba)
            .unwrap()
            .save(format!("{snaps}/icons-8bit.png"))
            .unwrap();
    }
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Pack(
        "default".into(),
    )));
    assert_eq!(chosen, Pack::Pixel);
    assert_eq!(kept, "8bit");
    assert_eq!(pack(), Pack::Default);
    assert!(stored(&folder)["icon_pack"].is_null());
    assert_eq!(app.layout.prefs.icon_pack, None);
}

#[test]
fn themes_icons_take_a_picture_of_ones_own() {
    use backcord_iced_kit::icons::Icon;
    let (mut app, folder) = preview();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 32, image::Rgba([230, 40, 40, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let icons = folder.path().join(crate::icon_skins::FOLDER);
    std::fs::create_dir_all(&icons).unwrap();
    std::fs::write(icons.join("Settings.png"), &png).unwrap();
    let task = app.update(Message::IconSkins(crate::icon_skins::Event::Chosen(
        "Settings".into(),
        Some(Ok("Settings.png".into())),
    )));
    super::bring(&mut app, task, |message| {
        matches!(message, Message::IconSkins(crate::icon_skins::Event::Tick))
    });
    assert!(backcord_iced_kit::icons::custom(Icon::Settings).is_some());
    assert_eq!(
        stored(&folder)["custom_icons"]["Settings"],
        "Settings.png",
        "kept"
    );
    if let Ok(snaps) = std::env::var("BACKCORD_FREE_LAYOUT_SNAPS") {
        let save = |app: &App, name: &str| {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                app.shell.frame,
                app.view(),
            );
            let (width, height, rgba) = super::drawn(&mut ui);
            image::RgbaImage::from_raw(width, height, rgba)
                .unwrap()
                .save(format!("{snaps}/{name}.png"))
                .unwrap();
        };
        save(&app, "icons-window");
    }
    open(&mut app, Section::Appearance);
    assert!(shows(&app, "Themes"), "the page draws with its Icons");
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Search(
        "sett".into(),
    )));
    {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(800.0, 1200.0),
            iced::widget::column(crate::icon_skins::settings(app.ctx())),
        );
        assert!(
            ui.find("Settings").is_ok(),
            "the search finds it, Reset beside it"
        );
        assert!(ui.find("Reset").is_ok());
    }
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Reset(
        "Settings".into(),
    )));
    assert!(backcord_iced_kit::icons::custom(Icon::Settings).is_none());
    assert!(stored(&folder)["custom_icons"].get("Settings").is_none());
    assert!(!icons.join("Settings.png").exists());
    let _ = app.update(Message::IconSkins(crate::icon_skins::Event::Search(
        String::new(),
    )));
}

/// The Terminal theme lays the window out as endcord does: its title line
/// with the server and channel, the composer's `[channel] > `, the status
/// line, the channel tree's branches, and messages led by their time.
#[test]
fn the_terminal_theme_lays_the_window_out_as_endcord() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("terminal"));
    assert!(crate::terminal::on(&app.theme));
    let title = crate::terminal::title_of(app.client.state())
        .trim()
        .to_owned();
    assert!(!title.is_empty());
    assert!(shows(&app, &title), "{title:?}");
    let prompt = crate::terminal::prompt(&app.ctx().header.name);
    assert!(shows(&app, &prompt), "{prompt:?}");
    assert!(shows(&app, "● "));
    assert!(shows(&app, "backcord"));
    assert!(shows(&app, "Settings"), "the settings at the tree's foot");
    assert!(shows(&app, "<"));
    // The tree's branches and messages led by their time.
    assert!(
        app.sidebar.tree.values().any(|lead| lead.contains("──")),
        "the rows have their branches"
    );
    assert!(
        app.sidebar
            .rows
            .iter()
            .any(|row| matches!(row, crate::sidebar::SideRow::Top(_))),
        "the place open tops the tree"
    );
    // F6 reaches that row too.
    let top = app
        .sidebar
        .rows
        .iter()
        .find_map(|row| match row {
            crate::sidebar::SideRow::Top(top) if top.open => Some(top.name.clone()),
            _ => None,
        })
        .expect("the open row");
    assert!(super::keyed(&app).iter().any(|(words, role, _)| {
        *words == top
            && matches!(
                role,
                crate::widgets::press::Role::Row {
                    list: crate::widgets::press::Listed::Channels,
                    selected: true,
                }
            )
    }));
    // The picture, to look at by hand when BACKCORD_TERMINAL_SHOT names a
    // file.
    if let Ok(path) = std::env::var("BACKCORD_TERMINAL_SHOT") {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (width, height, rgba) = super::drawn(&mut ui);
        let picture = image::RgbaImage::from_raw(width, height, rgba).expect("the picture");
        picture.save(path).expect("saved");
    }
    // Another theme puts BACKCORD's layout back.
    assert!(app.choose_theme("backdoor"));
    assert!(!shows(&app, &prompt));
    assert!(
        !app.sidebar
            .rows
            .iter()
            .any(|row| matches!(row, crate::sidebar::SideRow::Top(_))),
        "the usual list again"
    );
}

/// The era themes lay their wallpaper under the window and let it through
/// their grounds; each draws its own face. BACKCORD_ERA_SHOTS names a
/// folder for a picture of each.
#[test]
fn the_era_themes_show_their_wallpaper_through_glass() {
    let (mut app, _folder) = preview();
    // BACKCORD_ERA_OWN: a folder of wallpapers of one's own to try.
    if let Ok(own) = std::env::var("BACKCORD_ERA_OWN") {
        let to = app.client.root().join(crate::theme_kits::WALLPAPERS);
        std::fs::create_dir_all(&to).expect("the folder");
        for entry in std::fs::read_dir(own).expect("the pictures").flatten() {
            std::fs::copy(entry.path(), to.join(entry.file_name())).expect("copied");
        }
    }
    for (id, face) in [
        ("y2k", backcord_iced_kit::fonts::UiFace::Pixel),
        ("frutiger-aero", backcord_iced_kit::fonts::UiFace::Aero),
        ("windows-xp", backcord_iced_kit::fonts::UiFace::Xp),
        ("windows-7", backcord_iced_kit::fonts::UiFace::Seven),
    ] {
        crate::theme_kits::make_now(app.client.root(), id);
        assert!(app.choose_theme(id), "{id}");
        assert!(app.theme.sidebar.a < 1.0, "{id}: the lists are glass");
        assert!(crate::theme_kits::backdrop(&app).is_some(), "{id}");
        assert_eq!(backcord_iced_kit::fonts::UiFace::of_theme(id), face);
        if let Ok(folder) = std::env::var("BACKCORD_ERA_SHOTS") {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                app.shell.frame,
                app.view(),
            );
            let (width, height, rgba) = super::drawn(&mut ui);
            image::RgbaImage::from_raw(width, height, rgba)
                .expect("the picture")
                .save(format!("{folder}/{id}.png"))
                .expect("saved");
        }
    }
    assert_eq!(
        crate::theme_kits::icon_pack_now(),
        Some(backcord_iced_kit::icons::Pack::Glass),
        "Windows 7's are glass"
    );
    assert!(app.choose_theme("backdoor"));
    assert!(crate::theme_kits::backdrop(&app).is_none());
    assert!(
        !crate::theme_kits::keeps("windows-7"),
        "no wallpaper is kept for a theme not shown"
    );
    // Tried in Settings, each stays at hand until it closes.
    let _ = app.open_settings(crate::settings::Section::Appearance);
    for id in ["y2k", "windows-xp"] {
        crate::theme_kits::make_now(app.client.root(), id);
        assert!(app.choose_theme(id), "{id}");
    }
    assert!(crate::theme_kits::keeps("y2k"));
    let _ = app.close_settings();
    assert!(!crate::theme_kits::keeps("y2k") && crate::theme_kits::keeps("windows-xp"));
    assert!(app.choose_theme("backdoor"));
    assert!((app.theme.sidebar.a - 1.0).abs() < f32::EPSILON);
}

/// A colour of an era theme changed makes a copy of the person's own, which
/// keeps its wallpaper, icons, emoji and face; so does the editor's copy.
#[test]
fn a_copy_of_an_era_theme_keeps_its_look() {
    use crate::settings::{ThemeEvent, appearance_event};
    use backcord_iced_kit::{fonts::UiFace, icons::Pack};
    let (mut app, _folder) = preview();
    crate::theme_kits::make_now(app.client.root(), "windows-xp");
    assert!(app.choose_theme("windows-xp"));
    let whole = |app: &App| {
        assert!(crate::theme_kits::backdrop(app).is_some(), "its wallpaper");
        assert!(app.theme.sidebar.a < 1.0, "the lists are glass");
        assert_eq!(crate::theme_kits::icon_pack_now(), Some(Pack::Glossy));
        assert_eq!(crate::app::CHOSEN_FACE.get(), UiFace::Xp);
        // The emoji go by the same name.
        let look = crate::theme_kits::look_of(app, &app.theme.id);
        assert_eq!(look, "windows-xp");
    };
    whole(&app);
    open(&mut app, Section::Appearance);
    let accent = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "accent")
        .expect("accent");
    let _ = app.update(appearance_event(ThemeEvent::QuickPick(Some(accent))));
    let _ = app.update(appearance_event(ThemeEvent::QuickHsv([0.3, 0.5, 0.5])));
    assert!(app.theme.id.starts_with("custom:"), "{}", app.theme.id);
    whole(&app);
    let _ = app.update(appearance_event(ThemeEvent::New));
    assert_eq!(app.theme.id, "editing");
    whole(&app);
}

/// A copy of Discord Phoenix or Terminal keeps its face, icons and emoji
/// too, in Colours, in the editor and imported: they went by the theme's own
/// id, which a copy hasn't, and only the era themes' looked further.
#[test]
fn a_copy_of_phoenix_or_terminal_keeps_its_look() {
    use crate::settings::{ThemeEvent, appearance::ThemeFile, appearance_event};
    use backcord_iced_kit::{fonts::UiFace, icons::Pack};
    for (id, face, pack) in [
        ("discord", UiFace::Figtree, None),
        ("terminal", UiFace::Mono, Some(Pack::Pixel)),
        ("backdoor", UiFace::DmSans, None),
    ] {
        let (mut app, _folder) = preview();
        assert!(app.choose_theme(id));
        let whole = |app: &App| {
            assert_eq!(crate::app::CHOSEN_FACE.get(), face, "{id}");
            assert_eq!(crate::theme_kits::icon_pack_now(), pack, "{id}");
            assert_eq!(crate::theme_kits::look_of(app, &app.theme.id), id);
        };
        whole(&app);
        open(&mut app, Section::Appearance);
        let accent = backcord_core::theme::Theme::NAMES
            .iter()
            .position(|name| *name == "accent")
            .expect("accent");
        let _ = app.update(appearance_event(ThemeEvent::QuickPick(Some(accent))));
        let _ = app.update(appearance_event(ThemeEvent::QuickHsv([0.3, 0.5, 0.5])));
        assert!(app.theme.id.starts_with("custom:"), "{}", app.theme.id);
        whole(&app);
        let _ = app.update(appearance_event(ThemeEvent::New));
        assert_eq!(app.theme.id, "editing");
        whole(&app);
        let _ = app.update(appearance_event(ThemeEvent::Cancel));
        // A picked file comes read, its colours and its look.
        assert!(app.choose_theme("frost-blue"));
        let text = format!(
            r##"{{"name": "Mine", "base": "{id}", "colours": {{"accent": "#12ab34"}},
            "appearance": {{"round": 40}}}}"##
        );
        let file = std::sync::Arc::new(ThemeFile::read("mine.json", &text));
        let _ = app.update(appearance_event(ThemeEvent::Read(Some(file))));
        assert_eq!(app.theme.accent, crate::style::hex(0x12ab34));
        assert_eq!(app.layout.prefs.round, Some(40));
        whole(&app);
    }
}

/// A theme that turns by itself (the hour, Windows' mode) while another is
/// edited waits for the editor to close, rather than taking the edited one
/// out of sight; one chosen by hand shows at once.
#[test]
fn a_theme_turning_by_itself_leaves_the_edited_one_shown() {
    use crate::settings::{ThemeEvent, appearance_event};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::New));
    let _ = app.update(appearance_event(ThemeEvent::Dark(false)));
    let edited = app.theme.clone();
    assert!(app.turn_theme("discord"));
    assert!(app.theme == edited, "still the one edited");
    let _ = app.update(appearance_event(ThemeEvent::Cancel));
    assert_eq!(app.theme.id, "discord", "then the one it turned to");
    let _ = app.update(appearance_event(ThemeEvent::New));
    assert!(app.choose_theme("frost-blue"));
    assert_eq!(app.theme.id, "frost-blue");
}

/// In the Terminal theme the profile beside a DM is plain lines: the name,
/// the labels, the full profile as a bracketed link, no "Message" box.
#[test]
fn the_terminal_themes_profile_is_plain_lines() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("terminal"));
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(crate::profile::panel_shown(&app));
    assert!(shows(&app, "[ View Full Profile ]"));
    if let Ok(path) = std::env::var("BACKCORD_PROFILE_SHOT") {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (width, height, rgba) = super::drawn(&mut ui);
        let picture = image::RgbaImage::from_raw(width, height, rgba).expect("the picture");
        picture.save(path).expect("saved");
    }
}

/// A theme that turns by the hour does once a veil covers the window, at
/// once where nothing moves, and never over one chosen meanwhile.
#[test]
fn a_theme_that_turns_by_itself_turns_under_a_veil() {
    use crate::widgets::{come, motion};
    let (mut app, _folder) = preview();
    let night = |app: &mut App, id: &str| app.layout.prefs.night_theme = Some(id.into());
    let veil = || Message::Shell(crate::shell::Event::ThemeVeil);
    app.layout.prefs.auto_theme = Some(true);
    app.layout.prefs.day_theme = Some("discord".into());
    // Starting together, the day has no hours: it's night at any time.
    app.layout.prefs.day_from = Some("08:00".into());
    app.layout.prefs.night_from = Some("08:00".into());
    night(&mut app, "backdoor");
    let _ = app.update(Message::AutoTheme);
    assert_eq!(app.theme.id, "backdoor", "nothing moves in a test");
    assert!(app.theme_veil.is_none());
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    night(&mut app, "discord-light");
    let _ = app.update(Message::AutoTheme);
    assert_eq!(app.theme.id, "backdoor", "until it's covered");
    assert!(app.theme_veil.is_some());
    let _ = app.update(veil());
    assert_eq!(app.theme.id, "discord-light");
    assert_eq!(app.themes.chosen_id(), "discord-light");
    assert!(app.theme_veil.is_some(), "it lifts");
    let _ = app.update(veil());
    assert!(app.theme_veil.is_none());
    night(&mut app, "backdoor");
    let _ = app.update(Message::AutoTheme);
    assert!(app.choose_theme("discord"));
    let _ = app.update(veil());
    assert_eq!(app.themes.chosen_id(), "discord", "chosen by hand");
    come::set_arrivals(false);
}

/// A role's pale colour is kept on a dark theme and deepened on a light one
/// until it reads on the chat; one that reads already is kept there too.
#[test]
fn role_colours_read_on_a_light_theme() {
    use backcord_iced_kit::{style::hex, theme::contrast};
    let (app, _folder) = preview();
    let (pale, deep) = (0xf1_c4_0f, 0x20_22_25);
    let mut theme = app.theme.clone();
    crate::access::follow(&theme);
    assert_eq!(crate::access::role(Some(pale)), Some(pale));
    theme.dark = false;
    theme.chat = iced::Color::WHITE;
    theme.text = iced::Color::BLACK;
    crate::access::follow(&theme);
    let shown = crate::access::role(Some(pale)).expect("a colour");
    assert!(contrast(hex(shown), theme.chat) >= 4.4, "{shown:06x}");
    assert_eq!(crate::access::role(Some(deep)), Some(deep));
    crate::access::follow(&app.theme);
}

/// SPACING AND CORNERS: one click sets the corners and both spacings, each
/// still its own setting, and Custom brings the mix made by hand back.
#[test]
fn a_preset_sets_corners_and_spacing_and_custom_brings_ones_own_back() {
    use crate::settings::shape_presets::{OWN, place};
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    let choose = |app: &mut App, at: usize| {
        let event = crate::settings::ThemeEvent::Shape(at);
        let _ = app.update(crate::settings::appearance_event(event));
    };
    let now = |app: &App| {
        let prefs = &app.layout.prefs;
        (prefs.corners, prefs.group_space, prefs.list_space)
    };
    assert_eq!(place(&app.layout.prefs), 1, "Normal, as it first is");
    choose(&mut app, OWN);
    assert_eq!(now(&app), (None, None, None), "nothing made by hand yet");
    choose(&mut app, 0);
    assert_eq!(now(&app), (Some(60), Some(0), Some(0)));
    let kept = stored(&folder);
    assert_eq!(
        (&kept["corners"], &kept["list_space"]),
        (&60.into(), &0.into())
    );
    choose(&mut app, 2);
    assert_eq!(place(&app.layout.prefs), 2);
    // A slider moved makes it one's own; a preset, then Custom again.
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(pref(crate::settings::Pref::Corners(20, true)));
    assert_eq!(place(&app.layout.prefs), OWN);
    choose(&mut app, 1);
    assert_eq!(now(&app), (None, Some(1), Some(1)));
    choose(&mut app, OWN);
    assert_eq!(now(&app), (Some(20), Some(2), Some(2)));
    assert_eq!(stored(&folder)["shape_own"], serde_json::json!([20, 2, 2]));
    choose(&mut app, 1);
    crate::access::apply(&crate::layout::Prefs::default());
}

/// Icon weight is kept, applies at once, and Normal leaves nothing behind.
#[test]
fn icon_weight_is_chosen_kept_and_put_back() {
    use backcord_iced_kit::icons::{Weight, weight};
    let (mut app, folder) = preview();
    let choose = |app: &mut App, key: &str| {
        let event = crate::icon_skins::Event::Weight(key.into());
        let _ = app.update(Message::IconSkins(event));
    };
    assert_eq!(weight(), Weight::Normal);
    choose(&mut app, "bold");
    assert_eq!(weight(), Weight::Bold);
    assert_eq!(stored(&folder)["icon_weight"], "bold");
    // Another theme draws at it too.
    assert!(app.choose_theme("frost-blue"));
    assert_eq!(weight(), Weight::Bold);
    choose(&mut app, "normal");
    assert_eq!(weight(), Weight::Normal);
    assert!(stored(&folder)["icon_weight"].is_null());
}
