//! Settings: a theme chosen in Appearance shows at once and is kept, a
//! custom theme made, edited and deleted there, preferences kept across a
//! restart, a device chosen in Voice & video, and push to talk's key
//! recorded and kept; Account folding its pages, Account Info, Password &
//! Security's devices signing out and its password dialog, Account
//! Status, and Activities & Authorizations.

use backcord_core::voice;
use iced::keyboard::{Key, Location, key};

use super::{change, interact, local, present, preview, shows, start};
use crate::{
    app::{
        App, Message,
        layers::{Layer, Popup},
    },
    settings::{Event, Section, voice::Event as VoiceEvent},
};

/// Settings on a section, in a window tall enough to show its whole page.
fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

/// Whether a message brings the Clips Gallery's clips.
fn clips_listed(message: &Message) -> bool {
    matches!(
        message,
        Message::Settings(Event::Clips(crate::settings::ClipsEvent::Listed(..)))
    )
}

/// Settings on Clips, its folder read.
fn open_clips(app: &mut App) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let task = app.update(Message::Settings(Event::Open(Section::Clips)));
    super::bring(app, task, clips_listed);
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON")
}

/// A video's download starts from a message, with Settings closed, and says
/// how it went; and a file chosen as they closed is still taken.
#[test]
fn what_was_waited_for_is_kept_with_settings_closed() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Settings(Event::VideoDownloaded(Err(
        "gone".to_owned()
    ))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Couldn't download the video: gone")
    );
    let _ = app.update(Message::Settings(Event::SoundPadPicked(vec![
        "horn.mp3".into(),
    ])));
    assert_eq!(stored(&folder)["soundpad_sounds"][0], "horn.mp3");
    // Export Friends' file is written off the window's thread.
    let saved = "Saved 2 friends to friends.csv";
    let _ = app.update(Message::Settings(Event::FriendsWritten(saved.into())));
    assert_eq!(app.client.state().notice.as_deref(), Some(saved));
    // Not a theme: the notice says so, as the page would.
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::ThemeEvent::Imported(Some(("notes.json".into(), "{}".into()))),
    )));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("This file is not a BACKCORD theme.")
    );
    assert!(app.win.settings.get().is_none());
}

/// A feature's dialog goes with the page it was over, and Bulk Actions'
/// lists with Settings, however they close: a notification's click closes
/// them under the dialog.
#[test]
fn a_features_dialog_goes_with_its_page_and_with_settings() {
    use crate::settings::Extra;
    let (mut app, _folder) = preview();
    let bulk = || Message::Settings(Event::Extra(Some(Extra::BulkActions)));
    open(&mut app, Section::Extras);
    let _ = app.update(bulk());
    assert!(app.client.state().mass_actions.is_some());
    // As the command palette goes to another page.
    let _ = app.open_settings(Section::Voice);
    let shown = app.win.settings.get().expect("Settings");
    assert_eq!(shown.extra_open(), None);
    assert!(app.client.state().mass_actions.is_none());

    open(&mut app, Section::Extras);
    let _ = app.update(bulk());
    let _ = app.close_settings();
    assert!(app.client.state().mass_actions.is_none());
}

/// Settings open moving, once: their motion starts as they open, stays
/// through what's done in them, and turns to closing as they close, the
/// Settings closed kept, taking nothing, until they've been drawn going.
#[test]
fn settings_open_and_close_as_a_popup() {
    let (mut app, _folder) = preview();
    assert!(app.popups_moving().is_empty());
    open(&mut app, Section::Account);
    let opening = app.popups_moving();
    assert_eq!(opening.len(), 1, "Settings' motion");
    assert!(!opening[0].1, "opening");
    open(&mut app, Section::Appearance);
    assert_eq!(
        app.popups_moving(),
        opening,
        "the same motion, not a new one"
    );
    let _ = app.update(Message::Settings(Event::Close));
    assert!(app.win.settings.get().is_none(), "closed");
    assert!(app.win.settings.leaving().is_some(), "drawn going");
    assert_eq!(app.popups_moving(), [(opening[0].0, true)], "closing");
    // Escape is the window's again while they go.
    assert!(app.layers().all(|layer| layer != Layer::Settings));
    let _ = app.update(Message::PopupGone(Popup::Layer(Layer::Settings)));
    assert!(app.win.settings.leaving().is_none(), "gone");
    assert!(app.popups_moving().is_empty());
}

/// A plug-in's dialog goes by itself as it's closed, but with Settings,
/// and only with them, as they close under it.
#[test]
fn a_dialog_in_settings_closing_goes_with_them_and_leaves_nothing() {
    use crate::settings::Extra;
    use crate::widgets::{come, ghost, motion};
    let (mut app, _folder) = preview();
    let bulk = |open: bool| Message::Settings(Event::Extra(open.then_some(Extra::BulkActions)));
    open(&mut app, Section::Extras);
    let _ = app.update(bulk(true));
    // It moves here, as in the window.
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    // How much of the dialog is drawn going after a frame.
    let after_frame = |app: &App, came_in: bool| {
        let before = std::time::Instant::now();
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut frame = || {
            let now = iced::window::Event::RedrawRequested(std::time::Instant::now());
            ui.simulate([iced::Event::Window(now)]);
            let _ = super::drawn(&mut ui);
        };
        frame();
        if came_in {
            std::thread::sleep(std::time::Duration::from_millis(600));
            frame();
        }
        ghost::still_open("settings-extra", 0, before)
    };
    assert_eq!(after_frame(&app, true), 0.0, "open");
    let _ = app.update(bulk(false));
    assert!(after_frame(&app, false) > 0.0, "closed alone, it goes");
    let _ = app.update(bulk(true));
    assert_eq!(after_frame(&app, true), 0.0, "open again");
    let _ = app.update(Message::Settings(Event::Close));
    assert!(app.win.settings.leaving().is_some(), "drawn going");
    for _ in 0..3 {
        assert_eq!(after_frame(&app, false), 0.0, "in Settings alone");
    }
    let _ = app.update(Message::PopupGone(Popup::Layer(Layer::Settings)));
    assert_eq!(after_frame(&app, false), 0.0, "nothing after them");
}

/// Settings opened again as they close are the new ones, opening: the
/// ones going go at once.
#[test]
fn settings_opened_again_as_they_close_open_anew() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::Close));
    open(&mut app, Section::Appearance);
    assert!(app.win.settings.leaving().is_none());
    let moving = app.popups_moving();
    assert_eq!(moving.len(), 1);
    assert!(!moving[0].1, "opening");
}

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
    let _ = app.update(pref(crate::settings::Pref::GlassOpacity(0, false)));
    assert_eq!(app.layout.prefs.glass_opacity, Some(5), "as it's dragged");
    // The first digit typed of "30" stays as it is, drawn at the least.
    let _ = app.update(pref(crate::settings::Pref::GlassOpacity(3, true)));
    assert_eq!(app.layout.prefs.glass_opacity, Some(3));
    assert_eq!(crate::look_extras::glass_opacity(&app.layout.prefs), 5);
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
fn preferences_are_kept_across_a_restart() {
    let (mut app, folder) = preview();
    // The newest message sent at a time of its own, as Discord's are.
    change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        let last = messages.last_mut().expect("a message");
        let mut message = (**last).clone();
        message.timestamp = 1_790_000_000;
        *last = std::sync::Arc::new(message);
        state.messages = std::sync::Arc::new(messages);
    });
    open(&mut app, Section::Messages);
    interact(&mut app, |ui| {
        ui.click("12-hour").expect("the clock");
    });
    interact(&mut app, |ui| {
        ui.click("Show seconds").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Collapse long messages").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Large").expect("the text size");
    });
    assert!(app.layout.prefs.twelve_hour_clock && app.layout.prefs.clock_seconds);
    // The timeline's times follow at once: 9:41:05 PM, say.
    let time = &app.timeline.looks.last().expect("a message").time;
    assert!(
        time.matches(':').count() == 2 && (time.ends_with("AM") || time.ends_with("PM")),
        "{time}"
    );
    open(&mut app, Section::Notifications);
    interact(&mut app, |ui| {
        ui.click("Show desktop notifications").expect("the switch");
    });
    open(&mut app, Section::Advanced);
    interact(&mut app, |ui| {
        ui.click("Developer Mode").expect("the switch");
    });
    let again = start(&folder, true);
    let prefs = &again.layout.prefs;
    assert!(prefs.twelve_hour_clock && prefs.clock_seconds);
    assert!(again.layout.collapse_long && again.layout.developer_mode);
    assert_eq!(prefs.text_size, Some(2));
    assert_eq!(prefs.notifications, Some(false));
    // `layout.json` keeps them under the keys older versions wrote.
    let layout = stored(&folder);
    assert_eq!(layout["twelve_hour_clock"], true);
    assert_eq!(layout["notifications"], false);
}

/// Notifications offer which reactions to the account's messages notify
/// it, Discord's own setting, once Discord is linked.
#[test]
fn reaction_notifications_show_for_the_discord_account() {
    let (mut app, _folder) = preview();
    app.client.app.state.discord_linked = false;
    app.client.app.state.servers.clear();
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "Show desktop notifications"));
    assert!(!shows(&app, "Someone reacts to my messages"));
    let _ = app.update(Message::Settings(Event::Close));
    app.client.app.state.discord_linked = true;
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "Someone reacts to my messages"));
    assert!(shows(&app, "Only Direct Messages"));
}

/// New Server Settings, once Discord is linked: each switch chosen is kept
/// across a restart, and Mobile Push Notifications shows on until turned off.
#[test]
fn new_server_settings_are_chosen_and_kept() {
    let (mut app, folder) = preview();
    app.client.app.state.discord_linked = true;
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "NEW SERVERS"));
    assert_eq!(app.layout.prefs.new_servers, Default::default());
    interact(&mut app, |ui| {
        ui.click("Suppress @everyone and @here")
            .expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Mobile Push Notifications").expect("the switch");
    });
    let chosen = app.layout.prefs.new_servers;
    assert!(chosen.suppress_everyone && chosen.no_mobile_push);
    assert!(!chosen.mute && !chosen.suppress_roles && !chosen.mute_events);
    assert_eq!(stored(&folder)["new_servers"]["suppress_everyone"], true);
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.new_servers, chosen);
}

/// Disable All Notification Sounds, in Notifications and in the tray's
/// menu, silences every sound and is kept; each sound's own volume stays.
#[test]
fn disable_all_notification_sounds_silences_every_sound() {
    use crate::desktop::{Heard, TrayChoice};
    use backcord_core::sounds::Sound;
    let (mut app, folder) = preview();
    app.layout.voice.each_sound.insert(Sound::Join, 40);
    open(&mut app, Section::Notifications);
    assert!(
        Sound::ALL
            .iter()
            .all(|&sound| crate::call::audible(&app, sound))
    );
    interact(&mut app, |ui| {
        ui.click("Disable All Notification Sounds")
            .expect("the switch");
    });
    assert!(app.layout.prefs.disable_all_sounds);
    assert_eq!(stored(&folder)["disable_all_sounds"], true);
    assert!(
        Sound::ALL
            .iter()
            .all(|&sound| !crate::call::audible(&app, sound)),
        "none plays"
    );
    assert_eq!(app.layout.voice.each_sound.get(&Sound::Join), Some(&40));
    // The tray's row turns them back on.
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(Heard::Tray(
        TrayChoice::Sounds,
    ))));
    assert!(!app.layout.prefs.disable_all_sounds);
    assert_eq!(stored(&folder)["disable_all_sounds"], false);
    assert!(crate::call::audible(&app, Sound::Message));
}

/// A file chosen for a sound under Discord's makes a preset that plays it
/// for that sound alone, kept across a restart; deleting the preset plays
/// Discord's again and lets go of its copy.
#[test]
fn a_file_chosen_for_a_sound_makes_a_preset_that_deleting_lets_go() {
    use backcord_core::sounds::Sound;
    let (mut app, folder) = preview();
    open(&mut app, Section::Notifications);
    let root = folder.path();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures");
    assert!(crate::settings::copy_sound(root, &fixtures.join("../fake_discord.ts")).is_err());
    let chosen = crate::settings::copy_sound(root, &fixtures.join("soundboard-tone.mp3"))
        .expect("an MP3 BACKCORD plays");
    assert_eq!(chosen.name, "soundboard-tone.mp3");
    let copy = root.join("sounds").join(&chosen.file);
    assert!(copy.exists());
    let _ = app.update(Message::Settings(Event::SoundPicked(
        6,
        Some(Ok(chosen.clone())),
    )));
    let voice = &app.layout.voice;
    assert_eq!(voice.sound_preset, Some(0));
    assert_eq!(voice.sound_presets[0].name, "Preset 1");
    assert_eq!(voice.sound_presets[0].files[&Sound::Message], chosen);
    assert_eq!(voice.sound_file(root, Sound::Message), Some(copy.clone()));
    assert_eq!(voice.sound_file(root, Sound::Join), None);
    assert!(shows(&app, "soundboard-tone.mp3"));
    let again = start(&folder, true);
    assert_eq!(
        again.layout.voice.sound_presets,
        app.layout.voice.sound_presets
    );
    assert_eq!(again.layout.voice.sound_preset, Some(0));
    interact(&mut app, |ui| {
        ui.click("Delete preset").expect("the button");
    });
    assert!(app.layout.voice.sound_presets.is_empty());
    assert_eq!(app.layout.voice.sound_preset, None);
    assert!(!copy.exists(), "no preset chooses it");
}

#[test]
fn a_device_chosen_in_voice_settings_is_the_one_used() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let device = |id: &str, name: &str| voice::Device {
            id: id.into(),
            name: name.into(),
        };
        state.voice.microphones = vec![device("mic-a", "Desk"), device("mic-b", "Headset")];
        state.voice.microphone = Some("mic-a".into());
    });
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Desk"), "the one chosen");
    assert!(!shows(&app, "Headset"), "the rest only in the list");
    interact(&mut app, |ui| {
        ui.click("Desk").expect("the dropdown");
    });
    interact(&mut app, |ui| {
        ui.click("Headset").expect("its option");
    });
    assert_eq!(
        app.client.state().voice.microphone.as_deref(),
        Some("mic-b")
    );
    assert!(
        app.win.settings.get().is_some_and(|s| s.open.is_none()),
        "closed"
    );
}

#[test]
fn the_soundboard_volume_moves_with_its_drag() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Soundboard volume"));
    assert!(!shows(&app, "37%"));
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::SoundboardVolume(37, false)));
    assert!(shows(&app, "37%"), "the slider follows the drag");
    // Let go, what the drag left is sent, not what the slider was built
    // with, and the slider shows the core's volume again.
    let _ = app.update(voice(VoiceEvent::SoundboardVolume(80, true)));
    assert!(
        app.win
            .settings
            .get()
            .is_some_and(|settings| settings.voice.soundboard.is_none())
    );
    assert!(!shows(&app, "37%"));
}

#[test]
fn a_recorded_push_to_talk_key_is_named_and_kept() {
    use crate::settings::keybinds::recorded;
    use iced::keyboard::key::{Code, Physical};
    let v = recorded(
        &Key::Character("v".into()),
        Physical::Code(Code::KeyV),
        Location::Standard,
    )
    .expect("a key");
    assert_eq!(v.name, "V");
    if cfg!(target_os = "linux") {
        assert_eq!(v.scancode, 47, "evdev's, as winit gives it");
        assert_eq!(v.trigger.as_deref(), Some("v"));
    }
    let ctrl = recorded(
        &Key::Named(key::Named::Control),
        Physical::Code(Code::ControlRight),
        Location::Right,
    )
    .expect("a key");
    assert_eq!(ctrl.name, "Right Ctrl");
    if cfg!(target_os = "linux") {
        assert_eq!(ctrl.trigger.as_deref(), Some("Control_R"));
    }

    let (mut app, folder) = preview();
    open(&mut app, Section::Voice);
    interact(&mut app, |ui| {
        ui.click("Push to talk").expect("the input mode");
    });
    interact(&mut app, |ui| {
        ui.click("Record keybind").expect("the button");
    });
    assert!(app.recording_keybind());
    assert!(shows(&app, "Press a key..."));
    // The keys pressed together are the keybind once they're all up, and
    // show as they're pressed.
    let heard = |key: &backcord_core::keybinds::Key, pressed| {
        Message::Settings(Event::Heard(crate::settings::keybinds::Heard::Key {
            key: key.clone(),
            pressed,
            escape: false,
        }))
    };
    let _ = app.update(heard(&ctrl, true));
    let _ = app.update(heard(&v, true));
    assert!(shows(&app, "Right Ctrl + V") || shows(&app, "Ctrl + V"));
    let _ = app.update(heard(&v, false));
    assert!(app.recording_keybind(), "a key is still down");
    let _ = app.update(heard(&ctrl, false));
    assert!(!app.recording_keybind());
    assert!(shows(&app, "Edit keybind"));
    let layout = stored(&folder);
    assert_eq!(layout["input_mode"], "push_to_talk");
    assert_eq!(layout["push_to_talk_key"]["name"], "V");
    assert_eq!(layout["push_to_talk_key"]["with"][0]["name"], "Right Ctrl");
    // Escape, pressed first, stops without changing it.
    interact(&mut app, |ui| {
        ui.click("Edit keybind").expect("the button");
    });
    let escape = backcord_core::keybinds::Key {
        scancode: 1,
        name: "Escape".into(),
        trigger: None,
    };
    let _ = app.update(Message::Settings(Event::Heard(
        crate::settings::keybinds::Heard::Key {
            key: escape,
            pressed: true,
            escape: true,
        },
    )));
    assert!(!app.recording_keybind());
    assert_eq!(stored(&folder)["push_to_talk_key"]["name"], "V");
    // Where the key works, as its watcher tells from its own thread,
    // shows without anything else happening; a word from a watcher gone
    // since doesn't.
    let told = app.keybinds.count;
    let status = |reach| {
        crate::keybinds::Told::Status(backcord_core::keybinds::Status {
            reach,
            given: Default::default(),
        })
    };
    let everywhere = "Hold the key in any app to talk.";
    let _ = app.update(Message::Keybinds(
        told,
        status(backcord_core::keybinds::Reach::Everywhere),
    ));
    assert!(shows(&app, everywhere));
    let focused = backcord_core::keybinds::Reach::Focused("Your desktop has no global keys");
    let _ = app.update(Message::Keybinds(told - 1, status(focused.clone())));
    assert!(shows(&app, everywhere));
    // Kept while Settings are closed, for when they open.
    let _ = app.close_settings();
    let _ = app.update(Message::Keybinds(told, status(focused)));
    open(&mut app, Section::Voice);
    assert!(shows(
        &app,
        "Your desktop has no global keys, so push to talk works only while BACKCORD's window is in front."
    ));
    let again = start(&folder, true);
    assert_eq!(
        again
            .layout
            .voice
            .push_to_talk_key
            .as_ref()
            .map(backcord_core::keybinds::Shortcut::name),
        Some("Ctrl + V".to_owned())
    );
}

#[test]
fn keybinds_are_added_chosen_recorded_and_removed() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Keybinds);
    assert!(shows(&app, "Add a Keybind"));
    interact(&mut app, |ui| {
        ui.click("Add a Keybind").expect("the button");
    });
    assert!(shows(
        &app,
        "This action doesn't do anything! Please choose one from the drop down."
    ));
    let keybind = |event| Message::Settings(Event::Keybind(event));
    use crate::settings::keybinds::{Event as KeybindEvent, Heard, Target};
    let deafen = backcord_core::keybinds::Action::OFFERED
        .iter()
        .position(|&action| action == backcord_core::keybinds::Action::ToggleDeafen)
        .unwrap();
    let _ = app.update(keybind(KeybindEvent::Action(0, deafen)));
    assert!(shows(&app, "Toggle Deafen"));
    assert!(app.hears_restart());
    let _ = app.update(Message::Settings(Event::Record(Target::Row(0), true)));
    assert!(app.recording_keybind());
    assert!(!app.hears_restart(), "Ctrl+R may be the keybind");
    let d = backcord_core::keybinds::Key {
        scancode: 32,
        name: "D".into(),
        trigger: Some("d".into()),
    };
    for pressed in [true, false] {
        let _ = app.update(Message::Settings(Event::Heard(Heard::Key {
            key: d.clone(),
            pressed,
            escape: false,
        })));
    }
    assert!(!app.recording_keybind());
    assert!(app.hears_restart(), "recorded: Ctrl+R restarts again");
    let layout = stored(&folder);
    assert_eq!(layout["keybinds"][0]["action"], "toggle_deafen");
    assert_eq!(layout["keybinds"][0]["keys"]["name"], "D");
    assert_eq!(layout["keybinds"][0]["id"], 1);
    // The watcher watches it: a toggle from it deafens.
    assert!(
        app.keybinds
            .watched
            .iter()
            .any(|watched| watched.id == "keybind-1")
    );
    // As the account card's button: out of a call, the next one starts
    // deafened.
    let deafened =
        |app: &crate::app::App| (app.client.state().voice.deafened, app.layout.deafen_on_join);
    let before = deafened(&app);
    let _ = app.update(Message::Keybinds(
        app.keybinds.count,
        crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::ToggleDeafen),
    ));
    assert_ne!(deafened(&app), before);
    // Its switch turns it off, keeping its action and keys, and on again.
    assert!(shows(
        &app,
        "Toggle your speaker's playback on and off. Also disables your microphone while deafened."
    ));
    let _ = app.update(keybind(KeybindEvent::Enable(0, false)));
    assert_eq!(stored(&folder)["keybinds"][0]["disabled"], true);
    assert_eq!(stored(&folder)["keybinds"][0]["keys"]["name"], "D");
    assert!(app.keybinds.watched.is_empty(), "not watched while off");
    let _ = app.update(keybind(KeybindEvent::Enable(0, true)));
    assert!(stored(&folder)["keybinds"][0].get("disabled").is_none());
    assert_eq!(app.keybinds.watched.len(), 1);
    let _ = app.update(keybind(KeybindEvent::Remove(0)));
    assert!(!shows(&app, "Toggle Deafen"));
    assert_eq!(stored(&folder)["keybinds"], serde_json::json!([]));
    assert!(app.keybinds.watched.is_empty());
}

/// Two keybinds with the same keys say so, each naming the other, on the
/// Keybinds page and under push to talk's key; one switched off doesn't.
#[test]
fn keybinds_with_the_same_keys_say_so() {
    use backcord_core::keybinds::{Action, Binding, Key, Shortcut};
    let (mut app, _folder) = preview();
    let keys = |scancode, name: &str| {
        Shortcut::new(vec![Key {
            scancode,
            name: name.into(),
            trigger: None,
        }])
    };
    let row = |id, action, keys| Binding {
        id,
        action,
        keys,
        disabled: false,
    };
    app.layout.keybinds = vec![
        row(1, Action::ToggleMute, keys(32, "D")),
        row(2, Action::ToggleDeafen, keys(32, "D")),
        row(3, Action::ToggleCamera, keys(50, "M")),
    ];
    app.layout.voice.push_to_talk_key = keys(47, "V");
    open(&mut app, Section::Keybinds);
    let same =
        |name: &str| format!("These keys are also set for: {name}. Pressing them does both.");
    assert!(shows(&app, &same("Toggle Deafen")));
    assert!(shows(&app, &same("Toggle Mute")));
    assert!(!present(&app, &same("Toggle Camera")));
    app.layout.keybinds[1].disabled = true;
    assert!(!present(&app, &same("Toggle Deafen")));
    // Push to talk's own key counts only in push to talk.
    app.layout.keybinds[2].keys = keys(47, "V");
    let talk = |app: &crate::app::App| {
        crate::settings::keybinds::same_keys_note(
            &app.layout,
            crate::settings::keybinds::Target::Talk,
        )
    };
    app.layout.voice.input_mode = crate::layout::InputMode::VoiceActivity;
    assert_eq!(talk(&app), None);
    app.layout.voice.input_mode = crate::layout::InputMode::PushToTalk;
    assert_eq!(talk(&app), Some(same("Toggle Camera")));
}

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
    let _ = app.update(appearance_event(ThemeEvent::Reset(Part::Glow)));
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

/// Every key the core tags has its tag in Settings' pages.
#[test]
fn every_tagged_setting_has_its_tag() {
    let pages = [
        include_str!("../settings/pages/mod.rs"),
        include_str!("../settings/pages/about.rs"),
        include_str!("../settings/pages/account.rs"),
        include_str!("../settings/pages/advanced.rs"),
        include_str!("../settings/pages/discord.rs"),
        include_str!("../settings/pages/games.rs"),
        include_str!("../settings/pages/messages.rs"),
        include_str!("../settings/pages/notifications.rs"),
    ]
    .concat();
    for tag in &backcord_core::new_tags::NEW {
        assert!(
            pages.contains(&format!("self.fresh(\"{}\")", tag.key)),
            "{}",
            tag.key
        );
    }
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

#[test]
fn a_layout_key_of_the_wrong_kind_loses_only_itself() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    std::fs::write(
        folder.path().join("layout.json"),
        r#"{"theme": "backdoor", "collapse_long": "yes", "members_hidden": true}"#,
    )
    .expect("the layout");
    let app = start(&folder, true);
    assert_eq!(app.theme.id, "backdoor");
    assert!(app.layout.members_hidden);
    assert!(!app.layout.collapse_long);
}

#[test]
fn edit_profile_from_settings_closes_them_under_the_editor() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_user = Some("42".into()));
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::EditProfile));
    assert!(
        app.client.state().profile_editor.is_some(),
        "the editor opens"
    );
    assert!(app.win.settings.get().is_none(), "Settings close under it");
}

/// A call going on in Lounge, joined as the preview joins, unmuted
/// unless `muted`: after the join, which turns the microphone on.
fn in_a_call(app: &mut App, muted: bool) {
    for command in [
        voice::Command::Join("lounge".into()),
        voice::Command::Mute(muted),
    ] {
        app.client
            .dispatch(backcord_core::application::Action::Voice(command));
        let _ = app.sync();
    }
    let voice = &app.client.state().voice;
    assert_eq!(
        (voice.active(), voice.muted, voice.deafened),
        (true, muted, false)
    );
}

fn testing(app: &App) -> bool {
    app.win
        .settings
        .get()
        .is_some_and(|settings| settings.voice.testing && settings.voice.gate.is_some())
}

/// The call's microphone giving nothing: the dock says why, with Windows'
/// settings where Windows mutes it, until dismissed; another trouble says
/// itself again, and RNNoise takes over from a DeepFilterNet too heavy.
#[test]
fn the_dock_says_what_is_wrong_with_the_calls_microphone() {
    use backcord_core::{noise::Suppressor, voice::Silence};
    let (mut app, _folder) = preview();
    in_a_call(&mut app, false);
    let muted =
        "Well, it looks like your input device is muted in Windows settings. Let's fix that!";
    assert!(!shows(&app, muted));
    change(&mut app, |state| {
        state.voice.silence = Some(Silence::SystemMuted);
    });
    assert!(shows(&app, muted));
    assert!(shows(&app, "Visit Windows settings"));
    let put_away = Message::Call(crate::call::Event::Microphone(
        crate::call::microphone_notice::Event::Dismiss,
    ));
    let _ = app.update(put_away);
    assert!(!shows(&app, muted));
    change(&mut app, |state| {
        state.voice.silence = Some(Silence::NoInput);
    });
    assert!(shows(
        &app,
        "BACKCORD isn't detecting any input from your mic."
    ));
    assert!(!shows(&app, "Visit Windows settings"));
    change(&mut app, |state| {
        state.voice.silence = None;
        state.voice.speakers_away = true;
    });
    assert!(shows(
        &app,
        "Your speakers went away: the default ones are used until they're back."
    ));
    change(&mut app, |state| {
        state.voice.speakers_away = false;
        state.voice.struggling = true;
    });
    interact(&mut app, |ui| {
        ui.click("Use RNNoise").expect("the lighter one");
    });
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
}

/// The automatic sensitivity is on until one is chosen, the input profiles
/// set the processing and Custom comes back as it was, attenuation is kept,
/// and Reset Voice Settings asks, then puts it all back.
#[test]
fn voice_settings_have_discords_profiles_attenuation_and_reset() {
    use crate::layout::InputProfile;
    use backcord_core::noise::Suppressor;
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    assert!(app.layout.voice.finds_sensitivity());
    let _ = app.update(voice(VoiceEvent::FindSensitivity(false)));
    assert!(!app.layout.voice.finds_sensitivity());
    assert_eq!(stored(&folder)["automatic_sensitivity"], false);

    let isolation = app.layout.voice.input_profile();
    assert_eq!(isolation, InputProfile::VoiceIsolation);
    app.layout.voice.noise_suppression = Suppressor::RNNoise;
    assert_eq!(app.layout.voice.input_profile(), InputProfile::Custom);
    let _ = app.update(voice(VoiceEvent::Profile(1)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Studio);
    assert!(now.studio_voice && now.noise_suppression == Suppressor::Off);
    assert!(!now.microphone_wide(), "the microphone as it is");
    let _ = app.update(voice(VoiceEvent::Profile(2)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Custom);
    assert!(!now.studio_voice && now.noise_suppression == Suppressor::RNNoise);
    assert!(now.microphone_wide(), "widened again");
    let _ = app.update(voice(VoiceEvent::Profile(1)));
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Custom);
    assert!(now.microphone_wide() && now.studio_voice, "asked for");
    app.layout.voice.studio_voice = false;
    app.layout.voice.echo_reduction = None;

    assert!(shows(&app, "Streams you watch"));
    assert_eq!(
        shows(&app, "Other applications"),
        backcord_core::attenuation::APPS
    );
    assert!(!shows(&app, "When others speak"), "nothing goes down");
    let _ = app.update(voice(VoiceEvent::StreamAttenuation(60, true)));
    assert!(shows(&app, "When others speak"));
    assert_eq!(stored(&folder)["stream_attenuation"], 60);

    app.layout.voice.stream_app = Some("game".into());
    let _ = app.update(voice(VoiceEvent::AskReset(true)));
    assert!(present(&app, "Cancel"));
    assert_eq!(app.layout.voice.stream_attenuation, Some(60), "it asks");
    let _ = app.update(voice(VoiceEvent::Reset));
    let now = &app.layout.voice;
    assert!(now.finds_sensitivity() && now.stream_attenuation.is_none());
    assert_eq!(now.input_profile(), InputProfile::VoiceIsolation);
    assert_eq!(now.stream_app.as_deref(), Some("game"), "not this page's");
    assert!(stored(&folder)["stream_attenuation"].is_null());
    assert!(!shows(&app, "Cancel"));
}

/// Quality of Service and the persistent verification codes are off until
/// switched on, and kept; Reset Voice Settings turns them off again.
#[test]
fn how_calls_connect_is_chosen_and_kept() {
    let voice = |event| Message::Settings(Event::Voice(event));
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Quality of Service"));
    assert!(shows(&app, "Persistent verification codes"));
    assert!(!app.layout.voice.quality_of_service && !app.layout.voice.persistent_codes);
    let _ = app.update(voice(VoiceEvent::QualityOfService(true)));
    let _ = app.update(voice(VoiceEvent::PersistentCodes(true)));
    assert_eq!(stored(&folder)["quality_of_service"], true);
    assert_eq!(stored(&folder)["persistent_codes"], true);
    let _ = app.update(voice(VoiceEvent::Reset));
    assert!(!app.layout.voice.quality_of_service && !app.layout.voice.persistent_codes);
}

/// Push to talk's sounds are off until turned on; the others play.
#[test]
fn push_to_talks_sounds_start_off() {
    use crate::settings::Pref;
    use backcord_core::sounds::Sound;
    let (mut app, _folder) = preview();
    let press = Sound::ALL
        .iter()
        .position(|&sound| sound == Sound::TalkStart)
        .unwrap();
    assert_eq!(app.layout.voice.sound_gain(Sound::TalkStart), 0.0);
    assert_eq!(app.layout.voice.sound_gain(Sound::Moved), 1.0);
    open(&mut app, Section::Notifications);
    for (percent, kept) in [(100, Some(&100)), (0, None)] {
        let _ = app.update(Message::Settings(Event::Pref(Pref::EachSound(
            press, percent, true,
        ))));
        assert_eq!(app.layout.voice.each_sound.get(&Sound::TalkStart), kept);
    }
}

/// A program run as administrator in front is told of once in a call, and
/// Settings go on saying it.
#[test]
fn a_program_run_as_administrator_is_told_of_in_a_call() {
    use backcord_core::keybinds::{Reach, Status, administrator_note};
    let (mut app, _folder) = preview();
    let told = |reach| {
        crate::keybinds::Told::Status(Status {
            reach,
            given: Default::default(),
        })
    };
    let count = app.keybinds.count;
    let over = || told(Reach::EverywhereBut("game.exe".into()));
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(app.client.app.state.notice, None, "no call, no notice");
    in_a_call(&mut app, false);
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(
        app.client.app.state.notice,
        Some(administrator_note("game.exe"))
    );
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(app.client.app.state.notice, None, "once");
    let _ = app.update(Message::Keybinds(count, told(Reach::Everywhere)));
    assert_eq!(
        app.keybinds.page_note(),
        Some(administrator_note("game.exe"))
    );
}

#[test]
fn the_mic_test_deafens_a_call_while_it_plays_back_as_discords_does() {
    let (mut app, _folder) = preview();
    in_a_call(&mut app, false);
    open(&mut app, Section::Voice);
    assert!(shows(
        &app,
        "You'll be muted and deafened in your call while you test."
    ));
    interact(&mut app, |ui| {
        ui.click("Let's check").expect("the mic test's button");
    });
    assert!(testing(&app), "the meter plays the microphone back");
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    assert_eq!(call(&app), (true, true), "deafened, and so muted");
    assert!(shows(&app, "Stop testing"));
    interact(&mut app, |ui| {
        ui.click("Stop testing").expect("the button");
    });
    assert!(!testing(&app));
    assert_eq!(call(&app), (false, false), "as it was");
    // Undeafened while it plays, the test ends, as Discord's does.
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::MicTest)));
    assert!(testing(&app));
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            voice::Command::Deafen(false),
        ));
    let _ = app.sync();
    assert!(!testing(&app));
    assert!(!app.client.state().voice.deafened);
}

#[test]
fn leaving_voice_or_settings_ends_the_mic_test_and_the_call_hears_again() {
    let (mut app, _folder) = preview();
    in_a_call(&mut app, true);
    open(&mut app, Section::Voice);
    let mic_test = Message::Settings(Event::Voice(VoiceEvent::MicTest));
    let _ = app.update(mic_test.clone());
    assert!(app.client.state().voice.deafened);
    let _ = app.update(Message::Settings(Event::Open(Section::Advanced)));
    let voice = &app.client.state().voice;
    assert_eq!(
        (voice.muted, voice.deafened),
        (true, false),
        "muted as before"
    );
    open(&mut app, Section::Voice);
    assert!(!testing(&app), "it doesn't start again");
    let _ = app.update(mic_test);
    assert!(app.client.state().voice.deafened);
    let _ = app.update(Message::Settings(Event::Close));
    assert!(!app.client.state().voice.deafened, "closing ends it too");
}

#[test]
fn the_mic_test_without_a_call_deafens_nothing() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    assert!(!shows(
        &app,
        "You'll be muted and deafened in your call while you test."
    ));
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    let before = call(&app);
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::MicTest)));
    assert!(testing(&app));
    assert_eq!(call(&app), before);
}

/// Relationship Notifier's card in Extra Features, and its dialog's switch
/// for each removal it tells of, kept across a restart.
#[test]
fn relationship_notifier_chooses_what_it_tells_of_and_keeps_it() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Relationship Notifier".into(),
    )));
    assert!(shows(&app, "Relationship Notifier"));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::RelationshipNotifier,
    ))));
    for name in [
        "Friends",
        "Friend requests",
        "Group DMs",
        "Servers",
        "While offline",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Group DMs").expect("the switch");
    });
    assert_eq!(app.layout.prefs.relationship_groups, Some(false));
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.relationship_groups, Some(false));
    assert_eq!(stored(&folder)["relationship_groups"], false);
}

/// Fake Nitro's card in Extra Features, off as it starts, and its dialog:
/// the emoji size, masked links and received links as emoji, kept across a
/// restart.
#[test]
fn fake_nitro_starts_off_and_keeps_its_settings() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch("Fake Nitro".into())));
    assert!(shows(&app, "Fake Nitro"));
    assert_eq!(app.layout.prefs.fake_nitro, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::FakeNitro,
    ))));
    for name in [
        "EMOJI SIZE",
        "Use masked links",
        "Show received emoji links as emoji",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("96").expect("the size");
    });
    interact(&mut app, |ui| {
        ui.click("Use masked links").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Show received emoji links as emoji")
            .expect("the switch");
    });
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.fake_nitro_size,
            prefs.fake_nitro_masked,
            prefs.fake_nitro_received
        ),
        (Some(3), Some(false), Some(false))
    );
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.fake_nitro_size, Some(3));
    assert_eq!(stored(&folder)["fake_nitro_masked"], false);
    assert_eq!(stored(&folder)["fake_nitro_received"], false);
}

/// Badge Spoofer's card in Extra Features, off as it starts, and its
/// dialog's badges, house, Nitro and boost, kept across a restart. On, one's
/// own profile shows the badges chosen, with Discord's pictures asked for,
/// and anyone else's shows what Discord said.
#[test]
fn badge_spoofer_starts_off_and_dresses_only_ones_own_profile() {
    use backcord_core::{
        application::{Action, ProfileView},
        badge_spoofer::{BADGES, NITRO},
        chat::Profile,
    };
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Badge Spoofer".into(),
    )));
    assert!(shows(&app, "Badge Spoofer"));
    assert_eq!(app.layout.prefs.badge_spoofer, None, "off unless turned on");
    assert!(!app.client.state().badge_spoofer.on);
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::BadgeSpoofer,
    ))));
    for name in [
        "BADGES",
        "Discord Staff",
        "Completed a Quest",
        "HYPESQUAD HOUSE",
        "NITRO",
        "SERVER BOOSTER",
        "Show my real badges too",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Discord Staff").expect("its box");
    });
    interact(&mut app, |ui| {
        ui.click("Brilliance").expect("the house");
    });
    interact(&mut app, |ui| {
        ui.click("Gold").expect("the Nitro level");
    });
    interact(&mut app, |ui| {
        ui.click("1 year").expect("the boost");
    });
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.badge_spoofer_badges,
            prefs.badge_spoofer_houses,
            prefs.badge_spoofer_nitros,
            prefs.badge_spoofer_boosts
        ),
        (Some(1), Some(1 << 1), Some(1 << 3), Some(1 << 5))
    );
    // The core has the choice, still off.
    let spoofer = app.client.state().badge_spoofer;
    assert!(!spoofer.on && spoofer.has(0) && spoofer.nitro == 1 << 3);
    let again = start(&folder, true);
    assert_eq!(
        again.client.state().badge_spoofer,
        spoofer,
        "told as it starts"
    );
    assert_eq!(stored(&folder)["badge_spoofer_houses"], 2);
    // Another house beside it.
    interact(&mut app, |ui| {
        ui.click("Balance").expect("a second house");
    });
    assert_eq!(app.client.state().badge_spoofer.house, 0b110);
    interact(&mut app, |ui| {
        ui.click("Balance").expect("off again");
    });

    // Turned on, with one's own profile and someone else's on screen.
    app.layout.prefs.badge_spoofer = Some(true);
    app.client
        .dispatch(Action::SpoofBadges(app.layout.prefs.badge_spoofer()));
    let view = |id: &str| {
        std::sync::Arc::new(ProfileView {
            profile: Profile {
                id: id.into(),
                name: "Me".into(),
                handle: "me".into(),
                ..Default::default()
            },
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        state.profile = Some(view("42"));
    });
    let badges = |app: &App| -> Vec<String> {
        app.profiles
            .shown
            .as_ref()
            .expect("the profile")
            .look
            .badges
            .iter()
            .map(|badge| badge.description.clone())
            .collect()
    };
    assert_eq!(
        badges(&app),
        [
            "Discord Staff",
            "HypeSquad Brilliance",
            "Nitro Gold",
            "Server Booster: 1 year"
        ]
    );
    let pictures = crate::profile::profile_pictures(app.ctx());
    for hash in [BADGES[0].hash, NITRO[3].hash] {
        assert!(
            pictures.iter().any(|url| url.contains(hash)),
            "{hash}'s picture is asked for"
        );
    }
    change(&mut app, |state| state.profile = Some(view("7")));
    assert!(
        badges(&app).is_empty(),
        "another's profile is as Discord said"
    );
    // Off again, one's own shows its own.
    change(&mut app, |state| state.profile = Some(view("42")));
    assert_eq!(badges(&app).len(), 4);
    app.layout.prefs.badge_spoofer = Some(false);
    app.client
        .dispatch(Action::SpoofBadges(app.layout.prefs.badge_spoofer()));
    change(&mut app, |_| {});
    assert!(badges(&app).is_empty());
}

/// Game Activity's status while playing: off as it starts, Do Not Disturb
/// once on, another status chosen, all kept and handed to the core.
#[test]
fn status_while_playing_starts_off_and_keeps_its_status() {
    use crate::settings::GameEvent;
    let game = |event| Message::Settings(Event::Game(event));
    let (mut app, folder) = preview();
    open(&mut app, Section::Games);
    assert!(shows(&app, "Status while playing"));
    assert!(!shows(&app, "Do Not Disturb"), "its statuses only once on");
    assert_eq!(app.client.state().status_while_playing, None);
    let _ = app.update(game(GameEvent::StatusWhilePlaying(true)));
    assert!(shows(&app, "Do Not Disturb"));
    assert_eq!(
        app.client.state().status_while_playing.as_deref(),
        Some("dnd")
    );
    let _ = app.update(game(GameEvent::PlayingStatus(1)));
    assert_eq!(
        app.client.state().status_while_playing.as_deref(),
        Some("idle")
    );
    let layout = stored(&folder);
    assert_eq!(layout["status_while_playing"], true);
    assert_eq!(layout["playing_status"], "idle");
    let again = start(&folder, true);
    assert_eq!(
        again.client.state().status_while_playing.as_deref(),
        Some("idle")
    );
    let _ = app.update(game(GameEvent::StatusWhilePlaying(false)));
    assert_eq!(app.client.state().status_while_playing, None);
}

/// Ignore Activities: a game turned off is listed and kept, and with only
/// those turned on showing, the list it keeps is the other one.
#[test]
fn games_turned_off_are_kept_and_listed() {
    use crate::settings::GameEvent;
    let game = |event| Message::Settings(Event::Game(event));
    let (mut app, folder) = preview();
    open(&mut app, Section::Games);
    assert!(shows(&app, "Show only the ones turned on"));
    let _ = app.update(game(GameEvent::ShowActivity("Some Game".into(), false)));
    assert_eq!(app.layout.prefs.ignored_activities, ["Some Game"]);
    assert!(shows(&app, "Some Game"), "listed to turn on again");
    let _ = app.update(game(GameEvent::ShowActivity("some game".into(), true)));
    assert!(app.layout.prefs.ignored_activities.is_empty(), "case aside");
    let _ = app.update(game(GameEvent::OnlyAllowed(true)));
    let _ = app.update(game(GameEvent::ShowActivity("Other".into(), true)));
    assert_eq!(app.layout.prefs.allowed_activities, ["Other"]);
    assert!(app.layout.prefs.ignored_activities.is_empty());
    let layout = stored(&folder);
    assert_eq!(layout["only_allowed_activities"], true);
    assert_eq!(layout["allowed_activities"], serde_json::json!(["Other"]));
}

/// Music Rich Presence's card, off as it starts, and its dialog: Last.fm's
/// key only for Last.fm, what's written kept.
#[test]
fn music_rich_presence_starts_off_and_keeps_its_account() {
    use crate::settings::Pref;
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Music Rich Presence".into(),
    )));
    assert!(shows(&app, "Music Rich Presence"));
    assert_eq!(
        app.layout.prefs.music_presence, None,
        "off unless turned on"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::MusicPresence,
    ))));
    assert!(shows(&app, "Last.fm API key"));
    assert!(shows(&app, "Spotify first"));
    let _ = app.update(set(Pref::MusicPresence(true)));
    let _ = app.update(set(Pref::MusicPresenceText(0, "someone".into())));
    let _ = app.update(set(Pref::MusicPresenceText(1, "key".into())));
    let _ = app.update(set(Pref::MusicPresenceSpotifyFirst(false)));
    let data = app.layout.prefs.music_presence_data.clone().expect("kept");
    assert_eq!(
        (data.username.as_str(), data.api_key.as_str()),
        ("someone", "key")
    );
    assert!(!data.spotify_first);
    let _ = app.update(set(Pref::MusicPresenceService(
        backcord_core::extras::LISTENBRAINZ,
    )));
    assert!(!shows(&app, "Last.fm API key"), "ListenBrainz needs none");
    let layout = stored(&folder);
    assert_eq!(layout["music_presence"], true);
    assert_eq!(layout["music_presence_data"]["username"], "someone");
    assert_eq!(layout["music_presence_data"]["service"], 1);
}

/// Auto Delete's card in Extra Features, off as it starts, and its dialog's
/// times, kept across a restart.
#[test]
fn auto_delete_starts_off_and_keeps_its_time() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Auto Delete"));
    assert_eq!(app.layout.prefs.auto_delete, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::AutoDelete,
    ))));
    for name in ["DELETE AFTER", "30 seconds", "5 minutes", "7 days"] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("1 hour").expect("the time");
    });
    assert_eq!(app.layout.prefs.auto_delete_after, Some(4));
    assert_eq!(app.layout.prefs.auto_delete_since, None, "its time alone");
    // Turned on or off, when it was is kept: what was sent before stays.
    let turn = |app: &mut App, on: bool| {
        let _ = app.update(Message::Settings(Event::Pref(
            crate::settings::Pref::AutoDelete(on),
        )));
        app.layout.prefs.auto_delete_since
    };
    assert!(turn(&mut app, true).is_some());
    let since = turn(&mut app, false);
    assert!(since.is_some());
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.auto_delete_after, Some(4));
    assert_eq!(again.layout.prefs.auto_delete_since, since);
}

/// Auto-bump's card in Extra Features, off as it starts, and its dialog: the
/// warning under its switch, the channel's ID checked as it's written, what
/// Discord's side says of it, and when it last bumped, kept across a
/// restart.
#[test]
fn auto_bump_starts_off_warns_and_checks_its_channel() {
    use backcord_core::chat::AutoBumpStatus;
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::PluginSearch("Auto-bump".into())));
    assert!(shows(&app, "Auto-bump"));
    assert_eq!(app.layout.prefs.auto_bump, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::AutoBump,
    ))));
    for words in [
        "Bump automatically",
        "Automating commands from a user account goes against Discord's and DISBOARD's terms, and may get your account or your server penalised. Use it at your own risk.",
        "Last bump",
        "Never",
        "Next bump",
        "Not planned",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let bad =
        "This isn't a channel ID: it's 17 to 20 digits, as Copy ID in the channel's menu gives it.";
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "general".into(),
    )));
    assert!(shows(&app, bad));
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "1400000000000000102".into(),
    )));
    assert!(!shows(&app, bad));
    interact(&mut app, |ui| {
        ui.click("Bump automatically").expect("its switch");
    });
    assert_eq!(app.layout.prefs.auto_bump, Some(true));
    // Discord's side bumped, and found DISBOARD gone since.
    change(&mut app, |state| {
        state.auto_bump = AutoBumpStatus {
            last_ms: Some(1_790_000_000_000),
            error: Some("DISBOARD isn't in this channel's server.".into()),
            ..AutoBumpStatus::default()
        };
    });
    assert!(shows(&app, "DISBOARD isn't in this channel's server."));
    assert!(!shows(&app, "Never"));
    assert_eq!(app.layout.prefs.auto_bump_last, Some(1_790_000_000_000));
    let again = start(&folder, true);
    let prefs = &again.layout.prefs;
    assert_eq!(prefs.auto_bump, Some(true));
    assert_eq!(
        prefs.auto_bump_channel.as_deref(),
        Some("1400000000000000102")
    );
    assert_eq!(prefs.auto_bump_last, Some(1_790_000_000_000));
}

/// Auto-bump is the account's that turned it on or wrote its channel, kept
/// with it: a switch of account alone doesn't make it the other's.
#[test]
fn auto_bump_is_kept_with_the_account_that_set_it_up() {
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    change(&mut app, |state| state.discord_user = Some("42".into()));
    open(&mut app, Section::Extras);
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "1400000000000000102".into(),
    )));
    let _ = app.update(set(crate::settings::Pref::AutoBump(true)));
    let stored = || {
        crate::layout::Layout::read(folder.path())
            .prefs
            .auto_bump_user
    };
    assert_eq!(stored().as_deref(), Some("42"));
    change(&mut app, |state| state.discord_user = Some("43".into()));
    assert_eq!(app.layout.prefs.auto_bump_user.as_deref(), Some("42"));
    open(&mut app, Section::Extras);
    let _ = app.update(set(crate::settings::Pref::AutoBump(false)));
    assert_eq!(stored().as_deref(), Some("42"), "off is nobody's claim");
    let _ = app.update(set(crate::settings::Pref::AutoBump(true)));
    assert_eq!(stored().as_deref(), Some("43"));
}

/// The voice limiter under the speakers' volume: off as it starts, in dB as
/// it's dragged, and kept once let go.
#[test]
fn the_voice_limiter_starts_off_and_keeps_its_level() {
    let (mut app, folder) = preview();
    // Other tests' windows play their volumes as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Voice limiter"));
    assert_eq!(app.layout.voice.voice_limit, None, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, false)));
    assert!(shows(&app, "-12 dB"), "the slider follows the drag");
    let ceiling = backcord_core::volume::voice_limit().expect("on");
    assert!((ceiling - 10f32.powf(-12.0 / 20.0)).abs() < 1e-4);
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, true)));
    let stored = || crate::layout::Layout::read(folder.path()).voice.voice_limit;
    assert_eq!(stored(), Some(-12));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(40, true)));
    assert_eq!(stored(), None, "all the way up is off");
    assert_eq!(backcord_core::volume::voice_limit(), None);
}

/// The voice compressor under the limiter: off as it starts, kept once
/// set.
#[test]
fn the_voice_compressor_starts_off_and_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "VOICE COMPRESSOR"));
    assert!(shows(&app, "Strong"));
    assert!(!app.layout.voice.voice_compressor, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(true)));
    assert!(backcord_core::volume::voice_compressor());
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .voice_compressor
    );
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(false)));
    assert!(!backcord_core::volume::voice_compressor());
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .voice_compressor
    );
    // The presets: Strong, kept; Medium unless set; off again.
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(3)));
    assert!(backcord_core::volume::voice_compressor());
    assert_eq!(
        backcord_core::volume::voice_compressor_preset(),
        backcord_core::voice_compressor::Preset::Strong
    );
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_compressor);
    assert_eq!(stored.voice_compressor_preset, Some(2));
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(2)));
    assert_eq!(
        backcord_core::volume::voice_compressor_preset(),
        backcord_core::voice_compressor::Preset::Medium
    );
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(0)));
    assert!(!backcord_core::volume::voice_compressor());
}

/// The de-esser, under the compressor: off unless set, kept once set.
#[test]
fn the_voice_deesser_starts_off_and_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "De-esser"));
    assert!(!app.layout.voice.voice_deesser, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceDeEsser(true)));
    assert!(backcord_core::volume::voice_deesser());
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .voice_deesser
    );
    let _ = app.update(voice(VoiceEvent::VoiceDeEsser(false)));
    assert!(!backcord_core::volume::voice_deesser());
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .voice_deesser
    );
    // Noise reduction for others, beside it: off unless set, kept.
    assert!(shows(&app, "NOISE REDUCTION FOR OTHERS"));
    assert!(!app.layout.voice.voice_denoise, "off unless set");
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(1)));
    assert!(backcord_core::volume::voice_denoise());
    assert!(backcord_core::volume::voice_denoise_low_latency());
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_denoise && stored.voice_denoise_low_latency);
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(2)));
    assert!(!backcord_core::volume::voice_denoise_low_latency());
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(0)));
    assert!(!backcord_core::volume::voice_denoise());
}

/// Evening voices out is off unless turned on; attenuation's list leaves
/// an application alone; and the mic test's advice does what it says.
#[test]
fn voices_even_out_apps_are_left_alone_and_the_mic_test_advises() {
    use backcord_core::discord_audio::Check;
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    assert!(!app.layout.voice.voice_level && !backcord_core::volume::voice_level());
    let _ = app.update(voice(VoiceEvent::VoiceLevel(true)));
    assert!(backcord_core::volume::voice_level());
    assert_eq!(stored(&folder)["voice_level"], true);
    let _ = app.update(voice(VoiceEvent::VoiceLevel(false)));

    let _ = app.update(voice(VoiceEvent::AttenuationApps));
    let _ = app.update(voice(VoiceEvent::AttenuationAppsFound(vec![
        "Spotify".into(),
    ])));
    let _ = app.update(voice(VoiceEvent::AttenuateApp("Spotify".into(), false)));
    assert_eq!(stored(&folder)["attenuation_spares"][0], "Spotify");
    let _ = app.update(voice(VoiceEvent::Attenuation(50, true)));
    assert_eq!(
        shows(&app, "Spotify"),
        backcord_core::attenuation::APPS,
        "only where applications go down"
    );
    let _ = app.update(voice(VoiceEvent::AttenuateApp("Spotify".into(), true)));
    assert!(app.layout.voice.attenuation_spares.is_empty());

    app.win.settings.get_mut().expect("open").voice.checked = Some(Check::Quiet { slider: 180 });
    assert!(shows(
        &app,
        "Your voice is quiet: others may struggle to hear you."
    ));
    interact(&mut app, |ui| {
        ui.click("Set the microphone's volume to 180%")
            .expect("the fix");
    });
    assert_eq!(app.layout.voice.microphone_volume, Some(180));
    assert!(!shows(
        &app,
        "Your voice is quiet: others may struggle to hear you."
    ));
}

/// The stereo widener and the panning under echo reduction: on at 20% and
/// in the middle as they start, kept once set.
#[test]
fn the_stereo_widener_starts_on_and_panning_centred_and_are_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    open(&mut app, Section::Voice);
    assert!(app.layout.voice.microphone_wide(), "on unless turned off");
    assert_eq!(app.layout.voice.microphone_pan, None, "in the middle");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::MicWide(false)));
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .microphone_wide(),
        "kept off once turned off"
    );
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_wide()
    );
    // Dragged three steps left, then let go.
    let _ = app.update(voice(VoiceEvent::MicPan(7, false)));
    assert_eq!(app.layout.voice.microphone_pan, Some(-30));
    let _ = app.update(voice(VoiceEvent::MicPan(7, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_pan,
        Some(-30)
    );
    let _ = app.update(voice(VoiceEvent::MicPan(10, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_pan,
        None
    );
    // The intensity: 20% unless set, in 5% steps, kept.
    assert_eq!(app.layout.voice.microphone_width, None);
    assert_eq!(
        crate::settings::voice::width_value(&app.layout.voice),
        (20, 4)
    );
    let _ = app.update(voice(VoiceEvent::MicWidth(18, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_width,
        Some(90)
    );
    // The bit depth: 32 bit float unless set; the slider's 0 is 1 bit.
    assert_eq!(app.layout.voice.microphone_bits, None);
    let _ = app.update(voice(VoiceEvent::MicBits(7, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_bits,
        Some(8)
    );
    let _ = app.update(voice(VoiceEvent::MicBits(31, true)));
    assert_eq!(app.layout.voice.microphone_bits, None, "32 bit float");
    // The sample rate: 48 kHz unless set; 8 kHz kept.
    assert_eq!(app.layout.voice.microphone_rate, None);
    let _ = app.update(voice(VoiceEvent::MicRate(3, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_rate,
        Some(8_000)
    );
}

/// The high-pass and the gate on others' voices: off as they start, the
/// gate in dB as it's dragged, both kept.
#[test]
fn the_high_pass_and_the_voice_gate_start_off_and_are_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "HIGH-PASS FILTER"));
    assert!(shows(&app, "150 Hz"));
    assert!(shows(&app, "Voice gate"));
    assert!(!app.layout.voice.voice_high_pass, "off unless set");
    assert_eq!(app.layout.voice.voice_gate, None, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceHighPass(true)));
    assert!(backcord_core::volume::voice_high_pass());
    let _ = app.update(voice(VoiceEvent::VoiceGate(21, false)));
    assert!(shows(&app, "-50 dB"), "the slider follows the drag");
    assert_eq!(backcord_core::volume::voice_gate(), Some(-50.0));
    let _ = app.update(voice(VoiceEvent::VoiceGate(21, true)));
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_high_pass);
    assert_eq!(stored.voice_gate, Some(-50));
    let _ = app.update(voice(VoiceEvent::VoiceGate(0, true)));
    let _ = app.update(voice(VoiceEvent::VoiceHighPass(false)));
    assert_eq!(backcord_core::volume::voice_gate(), None);
    assert!(!backcord_core::volume::voice_high_pass());
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(!stored.voice_high_pass);
    assert_eq!(stored.voice_gate, None);
    // Its three cutoffs: 200 Hz, kept, then off again.
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(3)));
    assert!(backcord_core::volume::voice_high_pass());
    assert_eq!(backcord_core::volume::voice_high_pass_cutoff(), 200.0);
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_high_pass);
    assert_eq!(stored.voice_high_pass_cutoff, Some(200));
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(1)));
    assert_eq!(backcord_core::volume::voice_high_pass_cutoff(), 100.0);
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(0)));
    assert!(!backcord_core::volume::voice_high_pass());
}

/// The Dynamic Island: off unless turned on, and then while something
/// shows: a call's tabs with no Spotify linked too, the player only with one.
#[test]
fn the_dynamic_island_shows_spotify_only_when_on_and_linked() {
    let (mut app, _folder) = preview();
    let song = backcord_core::chat::NowPlaying {
        title: "Europe (Hardtekk)".into(),
        artists: "Gxnrc, DJ Yamazora".into(),
        cover: None,
        playing: true,
        likeable: true,
        liked: Some(false),
    };
    change(&mut app, |state| {
        state.spotify_linked = true;
        state.spotify = Some(song.clone());
    });
    assert!(!crate::island::shown(&app), "off unless turned on");
    assert!(!shows(&app, "Europe (Hardtekk)"));
    open(&mut app, Section::Appearance);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::Island(true),
    )));
    assert!(
        !present(&app, "Glow intensity"),
        "its look waits under More options"
    );
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::More(crate::settings::appearance::MORE_ISLAND),
    ));
    assert!(
        present(&app, "Glow intensity"),
        "its look's settings show once on and opened"
    );
    let _ = app.update(Message::Settings(Event::Close));
    assert!(crate::island::shown(&app));
    assert!(shows(&app, "Europe (Hardtekk)"));
    assert!(shows(&app, "Gxnrc, DJ Yamazora"));
    assert_eq!(crate::island::tabs(&app), [crate::island::Tab::Player]);
    change(&mut app, |state| state.spotify_linked = false);
    assert!(
        !crate::island::shown(&app),
        "the player only with a Spotify linked"
    );
    change(&mut app, |state| {
        state.voice.room = Some("lounge".into());
        state.voice.phase = backcord_core::voice::Phase::Connected;
    });
    assert!(
        crate::island::shown(&app),
        "a call shows it with no Spotify linked"
    );
    assert_eq!(
        crate::island::tabs(&app),
        [crate::island::Tab::Controls, crate::island::Tab::Status]
    );
    change(&mut app, |state| state.spotify_linked = true);
    assert_eq!(crate::island::tabs(&app).len(), 3, "Spotify's player stays");
    change(&mut app, |state| {
        state.voice.room = None;
        state.voice.phase = backcord_core::voice::Phase::Disconnected;
    });
    change(&mut app, |state| {
        state.spotify_linked = true;
        state.spotify = None;
    });
    assert!(!crate::island::shown(&app), "nothing playing and no call");
}

/// Devices, in the preview: listed as the page shows, this one apart, and
/// every other one signed out once it's confirmed.
#[test]
fn devices_show_this_one_apart_and_sign_out_once_confirmed() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Devices);
    assert!(shows(&app, "CURRENT DEVICE"));
    assert!(shows(&app, "LINUX · BACKCORD"));
    assert!(shows(&app, "ANDROID · DISCORD ANDROID"));
    interact(&mut app, |ui| {
        ui.click("Log out all known devices").expect("the button");
    });
    assert!(shows(&app, "Log out of all known devices?"));
    assert!(present(&app, "ANDROID · DISCORD ANDROID"), "nothing yet");
    interact(&mut app, |ui| {
        ui.click("Log Out").expect("the confirmation");
    });
    assert!(!present(&app, "Log out of all known devices?"));
    assert!(!present(&app, "ANDROID · DISCORD ANDROID"));
    assert!(!present(&app, "OTHER DEVICES"));
    assert!(shows(&app, "LINUX · BACKCORD"), "this one stays");
}

/// A list of devices that couldn't be read says why with Try again, not
/// that it's still loading.
#[test]
fn devices_that_couldnt_be_read_arent_loading() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Devices);
    change(&mut app, |state| {
        state.security.devices.list = None;
        state.security.devices.error = Some("No network".into());
    });
    assert!(shows(&app, "Try again"));
    assert!(!present(&app, "Loading..."));
}

/// Data & Privacy's consents that couldn't be read are asked for again
/// from there.
#[test]
fn consents_that_couldnt_be_read_have_a_retry() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::DataPrivacy);
    assert!(!present(&app, "Retry"));
    change(&mut app, |state| {
        state.data_privacy.consents.error = Some("No network".into());
    });
    assert!(shows(&app, "Retry"));
}

/// Password & Security's password dialog: it opens from Change Password,
/// says what doesn't fit as it's typed, and Escape closes it, forgetting
/// what was typed.
#[test]
fn the_password_dialog_checks_what_is_typed_and_escape_forgets_it() {
    use crate::settings::SecurityEvent;
    use backcord_core::application::AccountField;
    let (mut app, _folder) = preview();
    open(&mut app, Section::PasswordSecurity);
    assert!(shows(&app, "MULTI-FACTOR AUTHENTICATION"));
    assert!(shows(&app, "Enable Authenticator App"));
    interact(&mut app, |ui| {
        ui.click("Change Password").expect("the button");
    });
    assert!(shows(&app, "Update your password"));
    let write = |app: &mut App, field, words: &str| {
        let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Write(
            field,
            words.into(),
        ))));
    };
    write(&mut app, AccountField::Password, "old password");
    write(&mut app, AccountField::NewPassword, "short");
    assert!(shows(&app, "Must be between 8 and 72 in length."));
    write(&mut app, AccountField::NewPassword, "long enough");
    write(&mut app, AccountField::Confirm, "long enougH");
    assert!(shows(&app, "Passwords do not match!"));
    // While Discord answers, Escape leaves the dialog and Settings open.
    let busy = |app: &mut App, busy| {
        let editor = app.client.app.state.security.editor.as_mut();
        editor.expect("the dialog").busy = busy;
    };
    busy(&mut app, true);
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(app.client.app.state.security.editor.is_some());
    assert!(app.win.settings.is_open(), "still open");
    busy(&mut app, false);
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Update your password"));
    assert!(app.win.settings.is_open(), "Escape closed the dialog first");
    assert!(app.client.app.state.security.editor.is_none(), "forgotten");
}

/// Account folds its three pages under it in the column, unfolds showing
/// Account Info, and a search finds a page by its name.
#[test]
fn account_folds_its_pages_and_a_search_finds_them() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    assert!(shows(&app, "Password & Security"));
    assert!(shows(&app, "Account Status"));
    let _ = app.update(Message::Settings(Event::FoldAccount));
    assert!(!present(&app, "Password & Security"), "folded away");
    let _ = app.update(Message::Settings(Event::FoldAccount));
    assert!(shows(&app, "Password & Security"), "unfolded");
    interact(&mut app, |ui| {
        ui.click("Password & Security").expect("its row");
    });
    assert_eq!(
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section),
        Some(Section::PasswordSecurity)
    );
    assert!(shows(&app, "YubiKey"), "the preview's security key");
    assert!(!present(&app, "CURRENT DEVICE"), "on their own page");
    let _ = app.update(Message::Settings(Event::Search("status".into())));
    assert!(shows(&app, "Account Status"));
    assert!(!present(&app, "Themes"));
}

/// The column has Discord's groups and pages in Discord's order, then
/// BACKCORD's own, then What's New and the way out.
#[test]
fn the_column_follows_discords_settings_then_backcords_own() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let mut above = 0.0;
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    for row in [
        "User Settings",
        "Password & Security",
        "Account Status",
        "Family Center",
        "Authorized Apps",
        "Devices",
        "Connections",
        "Clips",
        "Data & Privacy",
        "Billing Settings",
        "Nitro",
        "Server Boost",
        "Subscriptions",
        "Gift Inventory",
        "Billing",
        "App Settings",
        "Themes",
        "Accessibility",
        "Voice & Video",
        "Chat",
        "Notifications",
        "Keybinds",
        "Language",
        "Streamer Mode",
        "Advanced",
        "Activity Settings",
        "Game Overlay",
        "BACKCORD",
        "Performance",
        "Security",
        "Updates",
        "PLUGINS",
        "Plugins",
        "What's New",
        "Back to sign in",
    ] {
        // The column's own, left of the page, under the last one: a name can
        // be a page's title or be in the window behind too.
        let found = ui.find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } if content == row && bounds.y > above && (72.0..320.0).contains(&bounds.x) => {
                    Some(bounds)
                }
                _ => None,
            },
        );
        above = found.unwrap_or_else(|_| panic!("{row} in its place")).y;
    }
    drop(ui);
    interact(&mut app, |ui| {
        ui.click("What's New").expect("its row");
    });
    assert_eq!(
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section),
        Some(Section::About)
    );
}

/// The names these pages had before still find them.
#[test]
fn old_names_find_the_new_pages() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::About);
    for (old, new) in [
        ("messages", "Chat"),
        ("stream proof", "Streamer Mode"),
        ("privacy & safety", "Data & Privacy"),
        ("appearance", "Themes"),
        ("game activity", "Registered Games"),
    ] {
        let _ = app.update(Message::Settings(Event::Search(old.into())));
        // Registered Games is left out of the preview.
        assert_eq!(present(&app, new), new != "Registered Games", "{old}");
    }
}

/// Family Center with a teen linked and a request sent: a list opens
/// further, and unlinking is asked about, Escape answering no; leaving the
/// page drops what it showed.
#[test]
fn family_center_shows_links_and_the_week_and_asks_before_unlinking() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::FamilyCenter);
    assert!(present(&app, "Robin") && present(&app, "Connected"));
    assert!(present(&app, "Sam") && present(&app, "Cancel request"));
    assert!(present(&app, "People messaged"));
    assert!(!present(&app, "Heidi"), "past the first five");
    assert!(!present(&app, "Show code"), "a parent's account has none");
    let family = |event| Message::Settings(Event::Family(event));
    let _ = app.update(family(crate::settings::FamilyEvent::More(
        backcord_core::chat::FamilyKind::PeopleMessaged,
    )));
    assert!(present(&app, "Heidi"));
    interact(&mut app, |ui| {
        ui.click("Unlink").expect("Robin's");
    });
    assert!(shows(&app, "Unlink Robin"));
    let settings = |input| family(crate::settings::FamilyEvent::Core(input));
    let _ = app.update(settings(backcord_core::application::FamilyInput::Confirm));
    assert!(shows(&app, "The preview can't change a Discord account."));
    let _ = app.update(settings(backcord_core::application::FamilyInput::Ask(None)));
    assert!(!present(&app, "Unlink Robin"));
    open(&mut app, Section::Nitro);
    assert!(app.client.state().family.overview.value.is_none());
}

/// Streamer Mode's switch is Stream Proof itself, and says to turn it on
/// first where Plugins has it off.
#[test]
fn streamer_mode_turns_stream_proof_on() {
    let (mut app, folder) = preview();
    open(&mut app, Section::StreamerMode);
    interact(&mut app, |ui| {
        ui.click("Enable Streamer Mode").expect("the switch");
    });
    assert!(app.stream_proof.active);
    interact(&mut app, |ui| {
        ui.click("Hold Back Notifications").expect("the switch");
    });
    assert_eq!(stored(&folder)["stream_proof_quiet"], false);
    interact(&mut app, |ui| {
        ui.click("Enable Streamer Mode").expect("the switch");
    });
    assert!(!app.stream_proof.active);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StreamProof(false),
    )));
    assert!(!present(&app, "Enable Streamer Mode"));
    assert!(shows(&app, "Stream Proof"));
}

/// OBS or XSplit running turns Stream Proof on only where that's chosen,
/// and off with them; what was done by hand stays, as does what this
/// account's own stream still needs.
#[test]
fn streamer_mode_follows_obs_only_where_chosen() {
    use crate::stream_proof::Event as Proof;
    let (mut app, folder) = preview();
    let runs = |on| Message::StreamProof(Proof::Broadcasting(on));
    let _ = app.update(runs(true));
    assert!(!app.stream_proof.active, "off unless chosen");
    assert!(crate::stream_proof::subscription(&app).is_none());
    open(&mut app, Section::StreamerMode);
    interact(&mut app, |ui| {
        ui.click("Turn On with OBS or XSplit").expect("the switch");
    });
    assert_eq!(stored(&folder)["stream_proof_programs"], true);
    assert!(crate::stream_proof::subscription(&app).is_some());
    let _ = app.update(runs(true));
    assert!(app.stream_proof.active);
    let _ = app.update(runs(false));
    assert!(!app.stream_proof.active, "off as it closes");
    // Turned off by hand while it runs, it stays off.
    let _ = app.update(runs(true));
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    let _ = app.update(runs(true));
    assert!(!app.stream_proof.active);
    let _ = app.update(runs(false));
    // Turned on by hand, it stays on.
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    let _ = app.update(runs(true));
    let _ = app.update(runs(false));
    assert!(app.stream_proof.active);
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    // The switch off takes back what it did.
    let _ = app.update(runs(true));
    assert!(app.stream_proof.active);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StreamProofPrograms(false),
    )));
    assert!(!app.stream_proof.active);
}

/// The column's head: a name that draws nothing gives way to the username,
/// and one with a display name style is drawn in it.
#[test]
fn the_columns_head_never_loses_the_name_and_draws_its_style() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    change(&mut app, |state| {
        state.account_name = Some("\u{3164}\u{200b}".into());
        state.account_username = Some("alice.b".into());
    });
    assert!(shows(&app, "alice.b"));
    // One in a style is drawn as a picture: no plain words of it are left in
    // the head.
    let head = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content: "Alice",
                    visible_bounds: Some(bounds),
                    ..
                } if bounds.y < 160.0 && (72.0..340.0).contains(&bounds.x) => Some(bounds),
                _ => None,
            },
        )
        .is_ok()
    };
    change(&mut app, |state| state.account_name = Some("Alice".into()));
    assert!(head(&app));
    change(&mut app, |state| {
        state.account_style = Some(backcord_core::chat::NameStyle::new(
            11,
            2,
            &[0xff_00_00, 0x00_00_ff],
        ));
    });
    assert!(!head(&app), "in its style");
}

/// Account Info masks the email until it's revealed, shows the age group
/// Discord assigned, and asks for the password before deleting the account.
#[test]
fn account_info_masks_the_email_and_asks_before_deleting() {
    use crate::settings::SecurityEvent;
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    assert!(shows(&app, "*******@example.org"));
    assert!(shows(&app, "Assigned by Discord."));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Reveal {
        email: true,
    })));
    assert!(shows(&app, "preview@example.org"));
    interact(&mut app, |ui| {
        ui.click("Delete Account").expect("the button");
    });
    assert!(shows(&app, "Delete account"));
    assert!(shows(&app, "Current Password"));
}

/// Signing out asks what goes with the account, and Escape closes the
/// question alone. The preview, which keeps nothing, isn't offered to keep it.
#[test]
fn signing_out_asks_and_escape_stays() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    app.win.settings.get_mut().expect("open").signing_out = true;
    assert!(shows(&app, "Sign out?"));
    assert!(shows(&app, "Sign out and delete"));
    assert!(!present(&app, "Sign out and keep"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Sign out?"));
    assert!(app.win.settings.is_open());
}

/// Its three buttons, for an account that can be kept, are on one row.
#[test]
fn signing_outs_three_buttons_are_on_one_row() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    app.client.app.state.preview = false;
    app.client.app.state.account = Some("1".into());
    app.client.app.state.discord_user = Some("1".into());
    app.client.app.state.account_name = Some("alice".into());
    app.win.settings.get_mut().expect("open").signing_out = true;
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let [cancel, delete, keep] = ["Cancel", "Sign out and delete", "Sign out and keep"]
        .map(|words| super::last(&mut ui, words));
    assert!((delete.y - keep.y).abs() < 1.0, "{delete:?} {keep:?}");
    assert!((cancel.y - keep.y).abs() < 1.0, "{cancel:?} {keep:?}");
}

/// Account Status shows the standing and the violations, active apart from
/// expired, and a review asked for one says the preview can't send it.
#[test]
fn account_status_lists_violations_and_asks_for_a_review() {
    use crate::settings::SecurityEvent;
    let (mut app, _folder) = preview();
    open(&mut app, Section::AccountStatus);
    assert!(shows(&app, "Your account is limited"));
    assert!(shows(&app, "ACTIVE VIOLATIONS — 1"));
    assert!(shows(&app, "EXPIRED VIOLATIONS — 1"));
    assert!(shows(&app, "You broke Discord's rules for Spam"));
    interact(&mut app, |ui| {
        ui.click("Let us know").expect("the review's button");
    });
    assert!(shows(&app, "Request a review"));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Signal(0))));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Submit)));
    assert!(shows(&app, "The preview can't change a Discord account."));
}

/// Connections and Authorized Apps: a search finds both by the name
/// Activities & Authorizations; Connections lists the preview's accounts with their
/// choices, a revoked one offering Reconnect, and asks before unlinking;
/// Authorized Apps shows what an app may do and asks before deauthorizing.
#[test]
fn activities_and_authorizations_list_connections_and_apps() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Search("authoriz".into())));
    assert!(shows(&app, "Connections"));
    assert!(shows(&app, "Authorized Apps"));
    assert!(!present(&app, "Themes"));
    let _ = app.update(Message::Settings(Event::Search(String::new())));
    open(&mut app, Section::Connections);
    assert!(shows(&app, "alice"));
    assert!(shows(&app, "Display Steam as your status"));
    assert!(shows(&app, "Display details on profile"));
    assert!(shows(&app, "This account has been revoked."));
    assert!(shows(&app, "Reconnect"));
    assert!(shows(&app, "ADD CONNECTION"));
    interact(&mut app, |ui| {
        ui.click("Display on profile")
            .expect("Steam's first choice");
    });
    let steam = |app: &App| {
        app.client
            .app
            .state
            .linked
            .connections
            .value
            .clone()
            .unwrap()[0]
            .clone()
    };
    assert!(!steam(&app).visible, "off at once");
    let _ = app.update(Message::Settings(Event::Linked(
        backcord_core::application::LinkedInput::Ask(Some(
            backcord_core::application::Unlink::Connection {
                kind: "steam".into(),
                id: steam(&app).id,
                name: "alice".into(),
            },
        )),
    )));
    assert!(shows(&app, "Unlink alice"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Unlink alice"), "Escape closed the question");
    assert!(app.win.settings.is_open());
    open(&mut app, Section::AuthorizedApps);
    assert!(shows(&app, "Statbot"));
    assert!(shows(&app, "Access your username, avatar, and banner"));
    assert!(shows(&app, "Know what servers you're in"));
    interact(&mut app, |ui| {
        ui.click("Deauthorize").expect("the app's button");
    });
    assert!(shows(&app, "Deauthorize Application"));
    assert!(shows(
        &app,
        "This action will remove the link between your Discord account and Statbot"
    ));
}

/// Billing Settings: Server Boost lists the preview's boosts, one unused
/// with Select a Server, which asks for a server and then before boosting
/// it, one on cooldown with its words, one pending cancellation with
/// Uncancel, which asks first; Gift Inventory lists the gifts with their
/// hidden link, Copy and Generate Link, and opens a code typed by hand as
/// a gift link's dialog, or says it isn't one.
#[test]
fn server_boost_and_gift_inventory_show_what_was_bought() {
    use backcord_core::application::{BoostQuestion, InventoryInput};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Billing Settings"));
    open(&mut app, Section::ServerBoost);
    assert!(shows(&app, "YOUR PLAN"));
    assert!(shows(&app, "No Nitro"), "the preview's account has none");
    assert!(shows(&app, "Active Boosts"));
    assert!(shows(&app, "You have 1 unused Boost"));
    assert!(shows(&app, "Looks like this Boost could use a new home!"));
    assert!(shows(&app, "Cooldown! Boost cannot be moved for 4 days."));
    assert!(present(&app, "Transfer Boost"));
    interact(&mut app, |ui| {
        ui.click("Select a Server")
            .expect("the unused boost's button");
    });
    assert!(shows(&app, "Search servers"));
    let server = app.client.state().servers[0].clone();
    assert!(shows(&app, server.name.as_str()));
    let _ = app.update(Message::Settings(Event::Inventory(InventoryInput::Ask(
        Some(BoostQuestion::Move {
            slot: "3".into(),
            server: server.id.clone(),
        }),
    ))));
    assert!(shows(&app, "Ready to Boost this server?"));
    assert!(shows(
        &app,
        "Boosting this server will prevent transferring this Boost to another server for 7 days."
    ));
    interact(&mut app, |ui| {
        ui.click("Boost").expect("the dialog's button");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(
        !present(&app, "Ready to Boost this server?"),
        "Escape closed it"
    );
    interact(&mut app, |ui| {
        ui.click("Uncancel Boost Subscription")
            .expect("the canceled boost's button");
    });
    assert!(shows(&app, "Would you like to uncancel this Server Boost?"));
    assert!(shows(&app, "Yes, Uncancel Now"));
    let _ = app.update(Message::Settings(Event::Inventory(InventoryInput::Ask(
        None,
    ))));

    open(&mut app, Section::GiftInventory);
    assert!(shows(&app, "Nitro (1 month)"));
    assert!(shows(&app, "2 copies"));
    assert!(shows(&app, "Gift code hidden. Use copy button."));
    assert!(shows(&app, "You have more gifts! Make another link?"));
    assert!(shows(&app, "Generate Link"));
    let _ = app.update(Message::Settings(Event::RedeemTyped("not a code".into())));
    let _ = app.update(Message::Settings(Event::Redeem));
    assert!(shows(&app, "Invalid code entered"));
    let _ = app.update(Message::Settings(Event::RedeemTyped(
        "https://discord.gift/2CG6SV9QtRxerJTgCYNDnU7M".into(),
    )));
    let _ = app.update(Message::Settings(Event::Redeem));
    let gift = app.client.state().gift.clone().expect("the gift's dialog");
    assert_eq!(gift.code, "2CG6SV9QtRxerJTgCYNDnU7M");
    assert_eq!(gift.room, None, "a typed code names no room");
}

/// Voice & video's Show cursor is Go Live's own choice: on until turned
/// off, and it changes the quality the next stream, or the one live, uses.
#[test]
fn show_cursor_hides_the_pointer_from_the_stream_and_shows_it_again() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    assert!(shows(&app, "SCREEN SHARE"));
    assert!(
        app.client.state().voice.quality.cursor,
        "on unless turned off"
    );
    interact(&mut app, |ui| {
        ui.click("Show cursor").expect("the switch");
    });
    assert!(!app.client.state().voice.quality.cursor);
    interact(&mut app, |ui| {
        ui.click("Show cursor").expect("the switch");
    });
    assert!(app.client.state().voice.quality.cursor);
}

/// Voice & video's advanced mode: off unless turned on, the page keeps to
/// Discord's own settings (noise suppression and echo reduction standing
/// in for Krisp and echo cancellation), BACKCORD's audio extras hidden but
/// still working as set; on, they show, and it's kept.
#[test]
fn voice_advanced_mode_shows_backcords_audio_extras_and_hiding_keeps_them() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let extras = [
        "Studio mode",
        "NOISE SUPPRESSION STRENGTH",
        "Stereo widener",
        "Panning",
        "Bit depth",
        "Sample rate",
        "Voice pitch (semitones)",
        "Voice limiter",
        "HIGH-PASS FILTER",
        "Voice gate",
        "VOICE COMPRESSOR",
    ];
    let discords = [
        "Advanced mode",
        "MICROPHONE",
        "SPEAKERS",
        "Microphone volume",
        "Speaker volume",
        "INPUT MODE",
        "NOISE SUPPRESSION IN DISCORD CALLS",
        "ECHO REDUCTION",
        "Soundboard volume",
        "CAMERA",
    ];
    assert!(!app.layout.prefs.voice_advanced(), "off unless turned on");
    for words in extras {
        assert!(!shows(&app, words), "hidden: {words}");
    }
    for words in discords {
        assert!(shows(&app, words), "Discord's: {words}");
    }
    let voice = |event| Message::Settings(Event::Voice(event));
    // Set while shown, then hidden: they keep working.
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(app.layout.prefs.voice_advanced());
    for words in extras {
        assert!(shows(&app, words), "shown: {words}");
    }
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(true)));
    let _ = app.update(voice(VoiceEvent::Studio(true)));
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, true)));
    assert_eq!(stored(&folder)["voice_advanced"], true);
    interact(&mut app, |ui| {
        ui.click("Advanced mode").expect("the switch");
    });
    assert!(!app.layout.prefs.voice_advanced());
    assert_eq!(stored(&folder)["voice_advanced"], false);
    assert!(!shows(&app, "VOICE COMPRESSOR"));
    assert!(backcord_core::volume::voice_compressor(), "still on");
    assert!(backcord_core::volume::voice_limit().is_some(), "still on");
    let kept = crate::layout::Layout::read(folder.path());
    assert!(kept.voice.voice_compressor && kept.voice.studio_voice && kept.voice.microphone_wide());
    assert_eq!(kept.voice.voice_limit, Some(-12));
    assert!(!kept.prefs.voice_advanced());
    // Kept across a restart.
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(start(&folder, true).layout.prefs.voice_advanced());
}

/// Studio mode's bit rate: under its switch while it's on, 320 kbit/s
/// unless chosen, from 1 to 510, taken at once and kept.
#[test]
fn studio_modes_bit_rate_is_320_unless_chosen_from_1_to_510() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(
        !shows(&app, "Studio mode bit rate"),
        "only with studio mode on"
    );
    let _ = app.update(voice(VoiceEvent::Studio(true)));
    assert!(shows(&app, "Studio mode bit rate"));
    assert_eq!(backcord_core::studio::bitrate(), 320, "320 unless chosen");
    let _ = app.update(voice(VoiceEvent::StudioBitrate(64, true)));
    assert_eq!(backcord_core::studio::bitrate(), 64);
    assert_eq!(stored(&folder)["studio_bitrate"], 64);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(0, true)));
    assert_eq!(backcord_core::studio::bitrate(), 1, "1 kbit/s at the least");
    assert_eq!(stored(&folder)["studio_bitrate"], 1);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(900, true)));
    assert_eq!(backcord_core::studio::bitrate(), 510, "510 at the most");
    assert_eq!(stored(&folder)["studio_bitrate"], 510);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(96, true)));
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.voice.studio_bitrate, Some(96));
    kept.voice.apply();
    assert_eq!(backcord_core::studio::bitrate(), 96);
    crate::layout::Voice::default().apply();
    assert_eq!(
        backcord_core::studio::bitrate(),
        320,
        "back to 320 unless chosen"
    );
    let _ = app.update(voice(VoiceEvent::Studio(false)));
    assert!(!shows(&app, "Studio mode bit rate"));
}

/// Advanced shows what the pictures kept on disk take, the sizes they may
/// take, and Clear, which has nothing to clear in the preview.
#[test]
fn advanced_shows_the_picture_cache_and_its_sizes() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Advanced);
    for words in [
        "PICTURE CACHE",
        "256 MB",
        "512 MB",
        "4 GB",
        "0 MB in 0 files",
        "Clear cache",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

/// Advanced's Settings Backup: Export and Import settings; a backup read
/// lists what it changes, old and new, and Apply writes it; a file that
/// isn't one says so.
#[test]
fn a_settings_backup_shows_what_it_changes_and_applies() {
    use crate::settings::backup;
    let (mut app, folder) = preview();
    open(&mut app, Section::Advanced);
    for words in ["SETTINGS BACKUP", "Export settings", "Import settings"] {
        assert!(shows(&app, words), "{words}");
    }
    let made = tempfile::tempdir_in(super::local()).expect("a folder");
    std::fs::write(made.path().join("layout.json"), r#"{"compact": true}"#).expect("a layout");
    let file = backup::export(made.path()).expect("exported").to_string();
    let restore = backup::read(folder.path(), file.as_bytes()).expect("a backup");
    let count = restore.changes.len();
    let read = |read| Message::Settings(Event::Backup(backup::Event::Read(Some(read))));
    let _ = app.update(read(Ok(std::sync::Arc::new(restore))));
    assert!(shows(&app, &format!("{count} settings will change:")));
    assert!(shows(&app, "Compact: Default → On"));
    assert!(shows(
        &app,
        "Apply restarts BACKCORD to use them, leaving any call."
    ));
    interact(&mut app, |ui| {
        ui.click("Apply").expect("Apply");
    });
    assert_eq!(stored(&folder)["compact"], serde_json::json!(true));
    assert!(
        app.win
            .settings
            .get()
            .is_none_or(|settings| settings.backup.restore.is_none())
    );
    let _ = app.update(read(
        backup::read(folder.path(), b"not a backup").map(std::sync::Arc::new),
    ));
    open(&mut app, Section::Advanced);
    assert!(shows(&app, "This file isn't a BACKCORD settings backup."));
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

/// Media Discord marked goes by the account's content filters: blurred
/// until clicked, blocked whatever is clicked, one's own never.
#[test]
fn sensitive_media_is_covered_as_the_accounts_filters_say() {
    use crate::media::Cover;
    use backcord_core::chat::{
        Attachment, ChatMessage, Sensitive,
        privacy::{MediaFrom, Privacy, Redaction},
    };
    let (mut app, _folder) = preview();
    let mut message = ChatMessage {
        item: "s".into(),
        sender: "discord:7".into(),
        attachments: vec![Attachment {
            name: "a.png".into(),
            image: true,
            sensitive: Sensitive {
                sexual: true,
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };
    let choose = |app: &mut App, redaction| {
        let mut privacy = Privacy::default();
        for from in [
            MediaFrom::FriendDms,
            MediaFrom::OtherDms,
            MediaFrom::Servers,
        ] {
            privacy.media[from as usize] = redaction;
        }
        change(app, |state| {
            state.discord_privacy = std::sync::Arc::new(privacy);
        });
    };
    let cover = |app: &App, message: &ChatMessage| {
        crate::message::attachments::cover(app.ctx(), message, 0)
    };
    choose(&mut app, Redaction::Show);
    assert_eq!(cover(&app, &message), None);
    choose(&mut app, Redaction::Blur);
    assert_eq!(cover(&app, &message), Some(Cover::Sensitive));
    let _ = crate::timeline::reveal(&mut app, "s", 0);
    assert_eq!(cover(&app, &message), None, "clicked");
    choose(&mut app, Redaction::Block);
    assert_eq!(cover(&app, &message), Some(Cover::Blocked));
    // In a list or a link's card there's no click: covered it stays, by
    // the filters of the room it's from.
    let in_list = |app: &App, message: &ChatMessage, room: Option<&str>| {
        crate::message::attachments::cover_in_list(
            app.ctx(),
            room,
            message,
            &message.attachments[0],
        )
    };
    choose(&mut app, Redaction::Blur);
    assert!(in_list(&app, &message, Some("discord:10:11")).is_some());
    let mut privacy = Privacy::default();
    privacy.media[MediaFrom::Servers as usize] = Redaction::Show;
    privacy.media[MediaFrom::OtherDms as usize] = Redaction::Block;
    change(&mut app, |state| {
        state.discord_privacy = std::sync::Arc::new(privacy);
    });
    assert!(in_list(&app, &message, Some("discord:10:11")).is_none());
    assert!(
        in_list(&app, &message, Some("discord:@me:5")).is_some(),
        "a stranger's DM, whatever room is open"
    );
    choose(&mut app, Redaction::Block);
    message.own = true;
    assert_eq!(cover(&app, &message), None, "one's own");
}

#[test]
fn messages_hide_reactions_and_show_spoilers_as_chosen() {
    use backcord_core::chat::{Attachment, ChatMessage, Reaction};
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Show emoji reactions"));
    assert!(shows(&app, "On servers I moderate"));
    let message = ChatMessage {
        item: "r".into(),
        author: "Sam".into(),
        body: "Look".into(),
        reactions: vec![Reaction {
            key: "👍".into(),
            count: 42,
            mine: false,
            ..Default::default()
        }],
        attachments: vec![Attachment {
            name: "plot.png".into(),
            size: None,
            image: true,
            dimensions: Some((64, 64)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: backcord_core::chat::Placement::Message,
            gif: None,
            spoiler: true,
            video: false,
            url: None,
            description: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(message.clone())]);
    });
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let covered = |app: &App| crate::message::attachments::covered(app.ctx(), &message, 0);
    assert!(covered(&app), "on click, by default");
    let _ = app.update(pref(crate::settings::Pref::Spoilers(2)));
    assert!(!covered(&app), "always");
    assert_eq!(stored(&folder)["spoilers"], 2);
    // The preview's room isn't a server this account moderates.
    let _ = app.update(pref(crate::settings::Pref::Spoilers(1)));
    assert!(covered(&app));
    let _ = app.update(pref(crate::settings::Pref::Reactions(false)));
    assert_eq!(app.layout.prefs.reactions, Some(false));
    assert_eq!(stored(&folder)["show_reactions"], false);
}

#[test]
fn content_and_social_asks_whether_dms_go_for_the_servers_joined_already() {
    use crate::settings::PrivacyEvent;
    use backcord_core::chat::{Command, DiscordCommand, PrivacyChange};
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    open(&mut app, Section::Privacy);
    for shown in [
        "Allow DMs from other server members",
        "Friends of friends",
        "Filter messages from non-friends (Recommended)",
        "Direct messages from others",
        "Friends & All Servers",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    let _ = app.update(Message::Settings(Event::Privacy(PrivacyEvent::AskDms(
        false,
    ))));
    assert!(super::shows(&app, "Server Privacy"));
    let _ = app.update(Message::Settings(Event::Privacy(PrivacyEvent::AnswerDms(
        Some(true),
    ))));
    assert!(!super::shows(&app, "Server Privacy"));
    let sent: Vec<_> = std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Privacy(change)) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        [PrivacyChange::DmsInNewServers {
            allowed: false,
            existing: Some(vec!["10".into()]),
        }]
    );
    assert!(
        !app.client.state().discord_privacy.dms_allowed_in("10"),
        "the server's own goes with it"
    );
    open(&mut app, Section::ActivityPrivacy);
    for shown in [
        "Share in all servers",
        "Allow friends to join my game",
        "Allow voice channel participants to join my game",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
}

/// Data & Privacy's "How Discord Uses My Data": the consents as Discord
/// says them, switching improvement off asking first, and the data request
/// with its choice of kinds, then holding off the next one.
#[test]
fn data_and_privacy_asks_for_the_data_and_changes_the_consents() {
    use crate::settings::DataEvent;
    use backcord_core::application::DataInput;
    use backcord_core::chat::{
        Command, Consent, Consents, DataAnswer, DataAsk, DiscordCommand, Event as Core, Harvest,
    };
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    let data = |input| Message::Settings(Event::Data(DataEvent::Do(input)));
    let sent = |app: &mut App| -> Vec<DataAsk> {
        std::mem::take(&mut app.client.sent)
            .into_iter()
            .filter_map(|command| match command {
                Command::Discord(DiscordCommand::Data(ask)) => Some(ask),
                _ => None,
            })
            .collect()
    };
    // The page is long: the window is made tall enough to show it whole.
    app.shell.frame.height = 6000.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::DataPrivacy)));
    assert_eq!(sent(&mut app), [DataAsk::Harvest, DataAsk::Consents]);
    app.client.apply(Core::Data(DataAnswer::Harvest(Ok(None))));
    app.client
        .apply(Core::Data(DataAnswer::Consents(Ok(Consents {
            personalization: false,
            usage_statistics: true,
        }))));
    for shown in [
        "HOW DISCORD USES MY DATA",
        "Use data to improve Discord",
        "Use data to personalize my Discord experience",
        "Request all of my data",
        "Request My Data",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    let _ = app.update(data(DataInput::Consent(Consent::Personalization, true)));
    assert_eq!(
        sent(&mut app),
        [DataAsk::SetConsent(Consent::Personalization, true)]
    );
    let _ = app.update(data(DataInput::Consent(Consent::UsageStatistics, false)));
    assert!(super::shows(&app, "Are you sure?"));
    assert!(super::shows(&app, "Yes, I'm sure"));
    assert!(sent(&mut app).is_empty(), "asked first");
    let _ = app.update(data(DataInput::AnswerStatistics(true)));
    assert_eq!(
        sent(&mut app),
        [DataAsk::SetConsent(Consent::UsageStatistics, false)]
    );

    let _ = app.update(data(DataInput::Request(true)));
    assert!(super::shows(&app, "Submit Data Request"));
    assert!(super::shows(&app, "Support Tickets"));
    assert!(super::shows(&app, "I've changed my mind"));
    let _ = app.update(data(DataInput::Kind(4)));
    let _ = app.update(data(DataInput::SubmitRequest));
    assert_eq!(
        sent(&mut app),
        [DataAsk::RequestHarvest(vec![
            "messages".into(),
            "guilds".into(),
            "activities".into(),
            "analytics".into()
        ])]
    );
    let again = backcord_core::clock::now_ms() + 20 * 24 * 3600 * 1000;
    app.client
        .apply(Core::Data(DataAnswer::Requested(Ok(Harvest {
            pending: true,
            delivered: false,
            email: "alice@example.org".into(),
            again_at: Some(again),
            staff: false,
        }))));
    assert!(super::shows(&app, "Request received"));
    let _ = app.update(data(DataInput::Request(false)));
    assert!(!super::present(&app, "Submit Data Request"));
    assert!(super::shows(
        &app,
        "We're preparing your data. We'll email it to alice@example.org when it's ready."
    ));
    assert!(super::shows(
        &app,
        &format!(
            "You recently requested a copy of your data. You can request again on {}.",
            backcord_core::clock::profile_day(again / 1000)
        )
    ));
}

/// Notifications lists the kinds of email Discord sends, each switched on
/// or off at once and sent to Discord.
#[test]
fn notifications_lists_the_email_settings_of_the_discord_account() {
    use crate::settings::DataEvent;
    use backcord_core::application::DataInput;
    use backcord_core::chat::{
        Command, DataAnswer, DataAsk, DiscordCommand, EmailSettings, Event as Core,
    };
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    open(&mut app, Section::Notifications);
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Data(DataAsk::EmailSettings))
    )));
    assert!(super::shows(&app, "Loading..."));
    app.client
        .apply(Core::Data(DataAnswer::EmailSettings(Ok(EmailSettings {
            categories: vec![
                ("communication".into(), true),
                ("tips".into(), true),
                ("recommendations_and_events".into(), false),
            ],
        }))));
    for shown in [
        "EMAIL NOTIFICATIONS",
        "Communication Emails",
        "Tip Emails",
        "Recommendations Emails",
        "Receive emails with helpful advice on how to use Discord and information on lesser known features.",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    assert!(
        !super::present(&app, "Social Emails"),
        "Discord didn't list it"
    );
    app.client.sent.clear();
    let _ = app.update(Message::Settings(Event::Data(DataEvent::Do(
        DataInput::Email("tips".into(), false),
    ))));
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Data(DataAsk::SetEmail(category, false)))
            if category == "tips"
    )));
    let on = |app: &App| {
        app.client
            .state()
            .data_privacy
            .email
            .value
            .as_ref()
            .unwrap()
            .on("tips")
    };
    assert!(!on(&app), "off at once");
}

/// Language lists English and Italian in their own words; one chosen is
/// kept in `layout.json` by Discord's locale code, and a search for it
/// finds the page.
#[test]
fn a_language_chosen_is_kept_by_its_locale_code() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Language);
    assert!(shows(&app, "SELECT A LANGUAGE"));
    assert!(shows(&app, "English, US"));
    assert_eq!(app.layout.prefs.language, None, "the system's until chosen");
    interact(&mut app, |ui| {
        ui.click("Italiano").expect("Italian");
    });
    assert_eq!(app.layout.prefs.language.as_deref(), Some("it"));
    assert_eq!(stored(&folder)["language"], "it");
    interact(&mut app, |ui| {
        ui.click("English, US").expect("English");
    });
    assert_eq!(stored(&folder)["language"], "en-US");
    let _ = app.update(Message::Settings(Event::Search("langu".into())));
    assert!(present(&app, "Language"));
}

/// A security key renames from its own name; Approve a Login takes the
/// link of another device's QR code, which the preview can't approve.
#[test]
fn a_key_renames_and_a_login_is_approved_from_its_link() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::PasswordSecurity);
    assert!(shows(&app, "YubiKey"));
    interact(&mut app, |ui| {
        ui.click("Rename").expect("the key's Rename");
    });
    assert!(shows(&app, "Rename your security key"));
    assert!(shows(&app, "New Key Name"));
    let editor = app.client.state().security.editor.as_ref().expect("open");
    assert_eq!(editor.name, "YubiKey");
    let _ = app.update(Message::Settings(Event::Security(
        crate::settings::SecurityEvent::Edit(None),
    )));
    open(&mut app, Section::Devices);
    interact(&mut app, |ui| {
        ui.click("Approve a Login").expect("Devices' button");
    });
    assert!(shows(
        &app,
        "Paste the link from the QR code shown on the device you're logging in to."
    ));
    assert!(shows(&app, "QR code link"));
    assert!(shows(&app, "Continue"));
}

/// Clips: clipping is off (Clips Off) until Manual or Auto & Manual is
/// chosen, which sets Discord's Alt + C as the clipping keybind where none
/// is; Auto & Manual is kept; the length is kept, and
/// the gallery lists the clips in their folder, newest first, and deletes
/// one.
#[test]
fn clips_turn_on_with_a_keybind_and_the_gallery_lists_and_deletes() {
    let (mut app, folder) = preview();
    let clips = folder.path().join("clips");
    std::fs::create_dir_all(&clips).unwrap();
    std::fs::write(clips.join("Clip 2026-01-01 10-00-00.mp4"), b"mp4").unwrap();
    app.layout.clips.folder = Some(clips.clone());
    open(&mut app, Section::Clips);
    assert!(
        shows(&app, "Loading…"),
        "a slow folder doesn't hold the window"
    );
    open_clips(&mut app);
    assert!(!app.layout.clips.enabled);
    assert!(shows(&app, "Clip 2026-01-01 10-00-00"));
    assert!(shows(&app, "Allow my voice to be recorded in Clips"));
    assert!(shows(&app, "Capture Settings"));
    interact(&mut app, |ui| {
        ui.click("Manual").expect("the mode");
    });
    assert!(app.layout.clips.enabled && !app.layout.clips.auto);
    let bound = app
        .layout
        .keybinds
        .iter()
        .find(|binding| binding.action == backcord_core::keybinds::Action::SaveClip)
        .expect("a clipping keybind");
    if cfg!(any(windows, target_os = "linux")) {
        assert_eq!(
            bound.keys.as_ref().map(|keys| keys.name()).as_deref(),
            Some("Alt + C")
        );
    }
    interact(&mut app, |ui| {
        ui.click("2 Minutes").expect("the length");
    });
    assert_eq!(app.layout.clips.length, 120);
    interact(&mut app, |ui| {
        ui.click("Auto & Manual").expect("the mode");
    });
    assert!(app.layout.clips.auto);
    interact(&mut app, |ui| {
        ui.click("Clips Off").expect("the mode");
    });
    assert!(!app.layout.clips.enabled);
    interact(&mut app, |ui| {
        ui.click("Auto & Manual").expect("the mode");
    });
    let layout = stored(&folder);
    assert_eq!(layout["clips"]["enabled"], true);
    assert_eq!(layout["clips"]["auto"], true);
    assert_eq!(layout["clips"]["length"], 120);
    // Delete asks first, on the clip's own row.
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the clip's Delete");
    });
    assert!(clips.join("Clip 2026-01-01 10-00-00.mp4").exists());
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("its way back");
    });
    assert!(!present(&app, "Delete it for good"));
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the clip's Delete");
    });
    assert!(shows(&app, "Delete it for good"));
    let clip = clips.join("Clip 2026-01-01 10-00-00.mp4");
    let task = app.update(Message::Settings(Event::Clips(
        crate::settings::ClipsEvent::Delete(clip.clone()),
    )));
    super::bring(&mut app, task, clips_listed);
    assert!(!clip.exists());
    assert!(shows(&app, "No clips yet."));
}

/// Edit Clip: a clip of the gallery opens in the editor in place of the
/// list, with its Crop Start and End, its crop and Customize, Add text and
/// Add image; Back returns to the list.
#[test]
fn a_clip_opens_in_the_editor_and_back_returns_to_the_list() {
    use backcord_core::{
        clips::{Recorder, edit::Clip},
        encode::{Colours, Effort, Encoder},
    };
    let (mut app, folder) = preview();
    let clips = folder.path().join("clips");
    std::fs::create_dir_all(&clips).unwrap();
    // A second of H264, a keyframe every half second.
    let recorder = Recorder::new(30);
    let mut encoder = Encoder::new(
        backcord_core::backcord_discord::rtp::Codec::H264,
        64,
        36,
        30,
        400,
        Effort::Light,
        false,
        Colours::Bt601,
    )
    .unwrap();
    let start = std::time::Instant::now();
    let rgba = vec![90u8; 64 * 36 * 4];
    for frame in 0..30u64 {
        let encoded = encoder
            .encode(&rgba, frame * 3000, frame % 15 == 0)
            .unwrap()
            .unwrap();
        recorder.frame(
            backcord_core::backcord_discord::rtp::Codec::H264,
            (64, 36),
            ((frame * 3000) as u32, encoded.keyframe),
            start + std::time::Duration::from_millis(frame * 1000 / 30),
            encoded.data,
        );
    }
    let path = clips.join("Clip 2026-01-01 10-00-00.mp4");
    recorder.save(path.clone());
    for _ in 0..500 {
        if !recorder.results().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.layout.clips.folder = Some(clips);
    open_clips(&mut app);
    assert!(shows(&app, "Edit Clip"), "the gallery's button");
    let clip = std::sync::Arc::new(Clip::open(&path).unwrap());
    let _ = app.update(crate::app::Message::Settings(
        crate::settings::Event::Clips(crate::settings::ClipsEvent::Opened(path, Ok(clip))),
    ));
    for words in [
        "Crop Start",
        "Crop End",
        "Customize",
        "Add text",
        "Add image",
        "Export",
        "Without a crop, text or image, the clip is cut without being encoded again, so it starts at the keyframe at or before Crop Start.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("9:16").expect("the crop");
    });
    assert!(shows(
        &app,
        "With a crop, text or image, every picture is encoded again as H264 at the clip's bitrate, which takes a moment."
    ));
    interact(&mut app, |ui| {
        ui.click("Add text").expect("the button");
    });
    assert!(shows(&app, "Text settings"));
    interact(&mut app, |ui| {
        ui.click("Back").expect("the button");
    });
    assert!(shows(&app, "Clips Gallery"));
    assert!(!shows(&app, "Crop Start"));
}

/// Clips' quality: the stream's own unless chosen, as a layout from
/// before it reads; Clip Resolution and Clip Frame Rate are kept and taken
/// by the clips saved.
#[test]
fn clip_quality_is_the_streams_own_until_chosen_and_kept() {
    let old: crate::clips::ClipsPrefs =
        serde_json::from_value(serde_json::json!({"enabled": true, "length": 60})).unwrap();
    assert_eq!(old.quality(), backcord_core::clips::Quality::SOURCE);
    let (mut app, folder) = preview();
    open(&mut app, Section::Clips);
    assert_eq!(
        app.layout.clips.quality(),
        backcord_core::clips::Quality::SOURCE
    );
    assert!(shows(&app, "Clip Resolution"));
    assert!(shows(&app, "Clip Quality"));
    interact(&mut app, |ui| {
        ui.click("720p").expect("the resolution");
    });
    interact(&mut app, |ui| {
        ui.click("30 FPS").expect("the frame rate");
    });
    assert_eq!(
        app.layout.clips.quality(),
        backcord_core::clips::Quality {
            height: 720,
            fps: 30,
            percent: 100,
        }
    );
    let layout = stored(&folder);
    assert_eq!(layout["clips"]["resolution"], 720);
    assert_eq!(layout["clips"]["frame_rate"], 30);
    assert_eq!(layout["clips"]["quality"], 100);
}

/// Game Overlay: off by default, its options only once it's on, and kept.
#[test]
fn the_game_overlay_is_off_by_default_and_its_options_are_kept() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Overlay);
    assert!(!app.layout.overlay.enabled);
    assert!(!shows(&app, "Avatar Size"));
    interact(&mut app, |ui| {
        ui.click("Enable Overlay").expect("the switch");
    });
    assert!(app.layout.overlay.enabled);
    assert!(shows(&app, "Avatar Size"));
    interact(&mut app, |ui| {
        ui.click("Only While Speaking").expect("Display Names");
    });
    assert_eq!(
        app.layout.overlay.names,
        crate::overlay::Display::OnlyWhileSpeaking
    );
    let layout = stored(&folder);
    assert_eq!(layout["overlay"]["enabled"], true);
    assert_eq!(layout["overlay"]["names"], "only_while_speaking");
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

/// The audio and video extras start off.
#[test]
fn audio_and_video_extras_start_off() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.screen_share_alert,
            prefs.silent_calls,
            prefs.stream_bitrate_on,
            prefs.custom_stream_preview_on,
            prefs.soundpad
        ),
        (None, None, None, None, None),
        "off unless turned on"
    );
}

/// Status Cycler starts off; its dialog adds statuses, which are kept
/// across a restart, and removes them.
#[test]
fn status_cycler_keeps_the_statuses_added() {
    use crate::status_cycler::Event as Cycle;
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert_eq!(app.layout.prefs.status_cycler, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::StatusCycler,
    ))));
    assert!(shows(&app, "STATUSES"));
    for status in ["  Studying  ", "Gaming"] {
        let _ = app.update(Message::StatusCycler(Cycle::Draft(status.into())));
        let _ = app.update(Message::StatusCycler(Cycle::Add));
    }
    // Nothing typed adds nothing.
    let _ = app.update(Message::StatusCycler(Cycle::Add));
    assert_eq!(
        app.layout.prefs.status_cycler_statuses.as_deref(),
        Some(&["Studying".to_owned(), "Gaming".to_owned()][..])
    );
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StatusCyclerRemove(0),
    )));
    let again = start(&folder, true);
    assert_eq!(
        again.layout.prefs.status_cycler_statuses,
        Some(vec!["Gaming".to_owned()])
    );
}

/// Messages' Code block colours and Markdown tables (both on) as they
/// start, each switched and kept.
#[test]
fn code_colours_and_markdown_tables_switch_from_messages() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Code block colours") && shows(&app, "Markdown tables"));
    assert!(crate::highlight::on() && crate::markdown::tables());
    interact(&mut app, |ui| {
        ui.click("Markdown tables").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Code block colours").expect("the switch");
    });
    assert_eq!(app.layout.prefs.markdown_tables, Some(false));
    assert_eq!(app.layout.prefs.code_colours, Some(false));
    assert!(!crate::markdown::tables() && !crate::highlight::on());
    assert_eq!(stored(&folder)["markdown_tables"], false);
    assert_eq!(stored(&folder)["code_colours"], false);
    crate::markdown::set_tables(true);
    crate::highlight::set_on(true);
}

/// Show Me Your Name, Show Roles in Chat and Staff Tags in Extra Features,
/// off as they start; Show Me Your Name's format and the staff Staff Tags
/// marks, kept.
#[test]
fn name_tags_start_off_and_keep_their_settings() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for name in ["Show Me Your Name", "Show Roles in Chat", "Staff Tags"] {
        let _ = app.update(Message::Settings(Event::PluginSearch(name.into())));
        assert!(shows(&app, name), "{name}");
    }
    let _ = app.update(Message::Settings(Event::PluginSearch(String::new())));
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.show_me_your_name,
            prefs.roles_in_chat,
            prefs.staff_tags
        ),
        (None, None, None),
        "off unless turned on"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::ShowMeYourName,
    ))));
    assert!(shows(&app, "Name (username)"));
    interact(&mut app, |ui| {
        ui.click("Name (display name, username)")
            .expect("the format");
    });
    assert_eq!(app.layout.prefs.name_format, Some(2));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::StaffTags,
    ))));
    for name in ["Owner", "Administrators", "Moderators"] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Moderators").expect("the switch");
    });
    assert_eq!(app.layout.prefs.staff_moderator, Some(false));
    assert_eq!(stored(&folder)["staff_moderator"], false);
    assert_eq!(stored(&folder)["name_format"], 2);
}

/// Plugins shows its cards in sections, and every card has one: a card
/// added with no section fails here until [`PluginGroup::of`] names it.
#[test]
fn every_plugin_card_is_in_a_section() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Writing and sending"));
    // A section folds shut on a click on its heading, kept, and opens again.
    interact(&mut app, |ui| {
        ui.click("Writing and sending").expect("the heading");
    });
    assert_eq!(app.layout.prefs.folded_plugin_groups, ["writing"]);
    assert!(!shows(&app, "Send Queue"), "folded shut");
    assert!(shows(&app, "Clickable Roles"), "the next section moves up");
    interact(&mut app, |ui| {
        ui.click("Writing and sending").expect("the heading");
    });
    assert!(app.layout.prefs.folded_plugin_groups.is_empty());
    let switches = crate::settings::plugin_switches(app.ctx());
    assert!(switches.len() > 80, "the cards are listed");
    // The title counts the cards on and all of them, whatever the search.
    let on = switches.iter().filter(|switch| switch.on).count();
    let count = format!("{on} on, {} in all", switches.len());
    assert!(shows(&app, &count), "{count}");
    let missing: Vec<String> = switches
        .into_iter()
        .filter(|switch| crate::settings::PluginGroup::of(&switch.flip).is_none())
        .map(|switch| switch.name)
        .collect();
    assert!(missing.is_empty(), "no section for {missing:?}");
}

/// Plugins' filter shows only the plugins on or only those off, wherever
/// their cards are at home, and leaves the list of switches whole.
#[test]
fn plugins_filter_by_on_and_off() {
    use crate::settings::PluginFilter;
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let all = crate::settings::plugin_switches(app.ctx()).len();
    // In small letters, as the search box itself would read the same.
    let _ = app.update(Message::Settings(Event::PluginSearch("fake nitro".into())));
    assert!(shows(&app, "Fake Nitro"));
    let _ = app.update(Message::Settings(Event::PluginFilter(PluginFilter::On)));
    assert!(!shows(&app, "Fake Nitro"), "it's off");
    let _ = app.update(Message::Settings(Event::PluginFilter(PluginFilter::Off)));
    assert!(shows(&app, "Fake Nitro"));
    assert_eq!(crate::settings::plugin_switches(app.ctx()).len(), all);
    let _ = app.update(Message::Settings(Event::PluginSearch("qqzzqq".into())));
    assert!(shows(&app, "No plugins found."));
}

/// Settings' sections fold: a page's under its heading, up to the next
/// heading, and the column's groups under their names. What's folded is
/// kept in layout.json, and a search shows every section open.
#[test]
fn settings_sections_fold_kept_and_open_in_a_search() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Show seconds"));
    interact(&mut app, |ui| {
        ui.click("CLOCK").expect("the heading");
    });
    assert_eq!(app.layout.prefs.folded_settings, ["messages/CLOCK"]);
    assert!(!shows(&app, "Show seconds"), "folded shut");
    assert!(
        shows(&app, "DATE FORMAT"),
        "the next heading's section stays"
    );
    assert!(shows(&app, "SHOW SPOILER CONTENT"), "the next group stays");
    assert_eq!(
        stored(&folder)["folded_settings"],
        serde_json::json!(["messages/CLOCK"])
    );
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(
        kept.prefs.folded_settings,
        ["messages/CLOCK"],
        "after a restart"
    );

    // A search opens it while it's on.
    let _ = app.update(Message::Settings(Event::Search("mess".into())));
    assert!(shows(&app, "Show seconds"), "open during the search");
    let _ = app.update(Message::Settings(Event::Search(String::new())));
    assert!(!shows(&app, "Show seconds"), "folded again after it");

    // The column's groups fold under their names.
    assert!(shows(&app, "Gift Inventory"));
    interact(&mut app, |ui| {
        ui.click("Billing Settings").expect("the group's name");
    });
    assert!(!shows(&app, "Gift Inventory"), "the group folded");
    assert!(
        app.layout
            .prefs
            .folded_settings
            .contains(&crate::settings::nav_key("Billing Settings"))
    );
    let _ = app.update(Message::Settings(Event::Search("gift".into())));
    assert!(shows(&app, "Gift Inventory"), "found by the search");
    let _ = app.update(Message::Settings(Event::Search(String::new())));

    // Both unfold again with a click.
    interact(&mut app, |ui| {
        ui.click("Billing Settings").expect("the group's name");
    });
    interact(&mut app, |ui| {
        ui.click("CLOCK").expect("the heading");
    });
    assert!(app.layout.prefs.folded_settings.is_empty());
    assert!(shows(&app, "Gift Inventory") && shows(&app, "Show seconds"));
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

#[test]
fn the_everyday_plugins_start_on_and_the_others_off() {
    let (app, _folder) = preview();
    let switches = crate::settings::plugin_switches(app.ctx());
    let on = |name: &str| {
        switches
            .iter()
            .find(|switch| switch.name == name)
            .unwrap_or_else(|| panic!("{name} is listed"))
            .on
    };
    for name in [
        "Platform Indicators",
        "Rejoin Voice",
        "Clickable Roles",
        "Permissions Viewer",
        "View Icons",
        "Message Link Previews",
        "Play videos in messages",
        "Original Images",
        "Save All Attachments",
        "ZIP Preview",
        "Link Check",
        "PDF Preview",
        "Office Preview",
        "Copy File Contents",
        "Fix File Extensions",
        "Copy Anything",
        "Find Reply",
        "Reply from Search",
        "Remember Reading Position",
        "ANSI Colours",
        "Mass Mention Shield",
        "Secret Guard",
        "Startup Integrity Check",
        "Better Joined Date",
        "Relationship Indicators",
        "Show Connections",
        "Context Menu Select Fix",
        "Keep Awake in Calls",
        "Mic Test Button",
        "No Nitro Upsell",
    ] {
        assert!(on(name), "{name} starts on");
    }
    for name in [
        "Fake Nitro",
        "Emulate Platforms",
        "Giveaway Joiner",
        "Undo Send",
    ] {
        assert!(!on(name), "{name} starts off");
    }
    let prefs = &app.layout.prefs;
    assert!(prefs.suspicious_files.unwrap_or(true) && prefs.scam_links.unwrap_or(true));
    assert!(prefs.markdown_tables.unwrap_or(true));
}

#[test]
fn plugins_about_a_page_show_on_it_and_plugins_search_still_finds_them() {
    let (mut app, _folder) = preview();
    let scratch = crate::settings::Settings::default();
    for (section, card) in [
        (Section::Appearance, "Window Material"),
        (Section::Voice, "Force Mono"),
        (Section::Messages, "Undo Send"),
        (Section::Notifications, "Quiet Hours"),
        (Section::Privacy, "Silent Typing"),
        (Section::Security, "Secret Guard"),
        (Section::Advanced, "Skip Confirmations"),
        (Section::Tools, "World Clock"),
    ] {
        {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(900.0, 20000.0),
                iced::widget::column(crate::settings::homed_plugins(&scratch, app.ctx(), section)),
            );
            assert!(ui.find(card).is_ok(), "{card} on its page");
        }
        // The page draws with them.
        open(&mut app, section);
        open(&mut app, Section::Extras);
        assert!(!shows(&app, card), "{card} not among Plugins' sections");
        let _ = app.update(Message::Settings(Event::PluginSearch(card.into())));
        assert!(shows(&app, card), "{card} found by Plugins' search");
        let _ = app.update(Message::Settings(Event::PluginSearch(String::new())));
    }
    // The rest stay in Plugins.
    assert_eq!(
        crate::settings::plugin_homes::home(&crate::settings::Pref::FakeNitro(true)),
        None
    );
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
    assert!((app.theme.sidebar.a - 1.0).abs() < f32::EPSILON);
}

/// The window tall enough that Appearance's switches under the eleven
/// theme cards are in view, as opening a page sizes it.
fn tall(app: &mut App) {
    app.shell.frame = iced::Size::new(2200.0, 4400.0);
    app.window = app.shell.frame;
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

/// Password & Security's passkeys, in a narrow window: a key named with
/// no spaces, the button or note that adds one and its dialog keep their
/// words inside, wrapped.
#[test]
fn passkeys_and_their_dialog_stay_inside_a_narrow_window() {
    use backcord_core::application::{AccountDialog, SecurityInput};
    let long = "SuperLongSecurityKeyNameWithoutSpaces_DellaRovereDiSanGiovanni";
    let (mut app, _folder) = preview();
    app.shell.frame = iced::Size::new(520.0, 760.0);
    crate::window_bar::fit_window(&mut app);
    open(&mut app, Section::PasswordSecurity);
    change(&mut app, |state| {
        if let Some(info) = state.security.info.value.as_mut() {
            for key in &mut info.keys {
                key.name = long.into();
            }
        }
    });
    let ours = |found: &String| {
        [
            long,
            "Register a passkey",
            "BACKCORD adds passkeys",
            "Name it so you can tell it apart",
            "Key Name",
        ]
        .iter()
        .any(|words| found.contains(words))
    };
    let check = |app: &App| {
        let window = app.ctx().look.window;
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), window, app.view());
        let area = iced::Rectangle::with_size(window);
        let spilt: Vec<String> = super::shop::spilling(&mut ui, area)
            .into_iter()
            .filter(ours)
            .collect();
        assert!(spilt.is_empty(), "{spilt:#?}");
    };
    assert!(present(&app, long), "the preview's key, renamed");
    check(&app);
    app.client
        .dispatch(backcord_core::application::Action::Security(
            SecurityInput::Edit(Some(AccountDialog::AddKey)),
        ));
    let _ = app.sync();
    assert!(shows(&app, "Register a passkey or security key"));
    check(&app);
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

/// Enter opens a page found by its own name or another it goes by, with no
/// setting found on it, whatever the accents and capitals.
#[test]
fn enter_in_the_search_opens_a_page_by_its_name() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    for (query, section) in [
        ("connections", Section::Connections),
        ("  ACCÓUNT  statús ", Section::AccountStatus),
        ("redeem", Section::GiftInventory),
        // The page of that name before a setting that only mentions it.
        ("privacy", Section::DataPrivacy),
    ] {
        let _ = app.update(Message::Settings(Event::Search(query.into())));
        let _ = app.update(Message::Settings(Event::FindFirst));
        assert_eq!(
            app.win
                .settings
                .get()
                .map(crate::settings::Settings::section),
            Some(section),
            "{query}"
        );
    }
    let _ = app.update(Message::Settings(Event::Search("zzqx".into())));
    let _ = app.update(Message::Settings(Event::FindFirst));
    assert!(shows(&app, "No results"));
}

/// Settings' search lists the settings that go by the words typed under
/// their page, and Enter opens the first one's page.
#[test]
fn a_search_finds_settings_by_other_words_and_goes_to_them() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::Search("autostart".into())));
    assert!(present(&app, "Advanced"));
    assert!(shows(&app, "Start when you sign in"));
    let _ = app.update(Message::Settings(Event::FindFirst));
    let section = |app: &App| {
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section)
    };
    assert_eq!(section(&app), Some(Section::Advanced));
    let _ = app.update(Message::Settings(Event::Search("colorblind".into())));
    assert!(shows(&app, "Saturation"));
    let _ = app.update(Message::Settings(Event::Search("krisp".into())));
    let _ = app.update(Message::Settings(Event::FindPlugins));
    assert_eq!(section(&app), Some(Section::Extras));
    // One of Voice's advanced settings turns them on, or its page
    // wouldn't have it; where it is lights up a moment.
    let _ = app.update(Message::Settings(Event::Find(
        Section::Voice,
        "Voice gate".to_owned(),
    )));
    assert_eq!(section(&app), Some(Section::Voice));
    assert!(app.layout.prefs.voice_advanced());
    assert!(present(&app, "Voice gate"));
    let _ = app.update(Message::Settings(Event::Landed(iced::Rectangle {
        x: 0.0,
        y: 80.0,
        width: 100.0,
        height: 20.0,
    })));
    assert!(present(&app, "Voice gate"), "under its light");
}

/// Bulk Actions deletes in servers only what it counted, and says what a
/// run didn't reach.
#[test]
fn deleting_in_servers_counts_first_and_names_what_it_missed() {
    use crate::settings::Extra;
    use backcord_core::application::{MissedWhy, ServerMiss, ServersRun};
    let (mut app, _folder) = preview();
    app.layout.prefs.bulk_actions = Some(true);
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::BulkActions))));
    assert!(present(&app, "Count my messages"));
    assert!(!present(&app, "Delete these messages"), "nothing counted");

    let run = ServersRun {
        total: 2,
        done: 2,
        deleted: 5,
        missed: vec![ServerMiss {
            server: "Club".into(),
            channels: vec!["general".into()],
            messages: 3,
            why: MissedWhy::Messages,
        }],
        ended: true,
        ..ServersRun::default()
    };
    app.client.app.state.wipe_servers.run = Some(run.clone());
    assert!(present(
        &app,
        "Last run: 2 of 2 servers done, 5 messages deleted"
    ));
    assert!(present(
        &app,
        "Club: 3 messages Discord wouldn't delete, in #general"
    ));
    // Paused, it goes on or is cancelled before another is asked for.
    app.client.app.state.wipe_servers.run = Some(ServersRun {
        error: Some("No connection.".into()),
        ..run
    });
    assert!(present(&app, "Go on now"));
    assert!(!present(&app, "Count my messages"));
}

/// With many servers the list stays short, and a field finds one by name;
/// Select All goes meanwhile, as it would tick those out of sight.
#[test]
fn deleting_in_servers_finds_a_server_among_many() {
    use crate::settings::Extra;
    use backcord_core::chat::ChatServer;
    let (mut app, _folder) = preview();
    app.layout.prefs.bulk_actions = Some(true);
    app.client.app.state.servers = (0..200)
        .map(|at| {
            std::sync::Arc::new(ChatServer {
                id: format!("discord:{at}"),
                name: format!("Guild number {at}"),
                discord: true,
                ..ChatServer::default()
            })
        })
        .collect();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::BulkActions))));
    assert!(present(&app, "Servers ticked: 0"));
    let _ = app.update(Message::Settings(Event::ServersFind("NUMBER 137".into())));
    assert!(present(&app, "Guild number 137"));
    assert!(!present(&app, "Guild number 13"));
}
