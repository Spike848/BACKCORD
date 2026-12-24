//! The plug-ins of `settings/pages/mq7_plugins.rs` and `mq7.rs`.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    mq7::Event as Mq7Event,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq7_plugins::{self, Mq7, Setting},
    },
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::Mq7(setting)));
}

fn dialog(app: &mut App, plugin: Mq7) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq7(plugin)))));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn they_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq7::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mq7_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mq7(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq7_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq7_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq7_plugins::is_on(&kept.prefs, Mq7::Trophies),
        "after a restart"
    );
}

/// Stream Crop's shape is chosen in its dialog and kept; only a watched
/// stream is cut, in the shape chosen.
#[test]
fn stream_crop_cuts_streams_to_the_shape_chosen() {
    let (mut app, folder) = preview();
    assert_eq!(crate::mq7::crop(&app.layout.prefs, true, false), None);
    set(&mut app, Setting::On(Mq7::StreamCrop, true));
    assert_eq!(crate::mq7::crop(&app.layout.prefs, true, false), Some(0.0));
    dialog(&mut app, Mq7::StreamCrop);
    assert!(shows(&app, "Fill the tile"));
    interact(&mut app, |ui| {
        ui.click("21:9").expect("the shape");
    });
    assert_eq!(stored(&folder)["mq7_text"]["crop_shape"], "21:9");
    assert_eq!(
        crate::mq7::crop(&app.layout.prefs, true, false),
        Some(21.0 / 9.0)
    );
    assert_eq!(crate::mq7::crop(&app.layout.prefs, false, true), None);
    interact(&mut app, |ui| {
        ui.click("Cut cameras too").expect("the switch");
    });
    assert!(crate::mq7::crop(&app.layout.prefs, false, true).is_some());
}

/// Camera Image's sliders reach the core only while it's on, and Reset
/// puts them back.
#[test]
fn camera_image_hands_its_sliders_to_the_camera() {
    let (mut app, folder) = preview();
    set(
        &mut app,
        Setting::Text(mq7_plugins::EXPOSURE.into(), "140".into()),
    );
    set(
        &mut app,
        Setting::Text(mq7_plugins::SATURATION.into(), "0".into()),
    );
    assert_eq!(backcord_core::mq7_camera::get(), (0, 100), "off");
    set(&mut app, Setting::On(Mq7::CameraImage, true));
    assert_eq!(backcord_core::mq7_camera::get(), (40, 0));
    assert_eq!(stored(&folder)["mq7_text"]["exposure"], "140");
    dialog(&mut app, Mq7::CameraImage);
    assert!(shows(&app, "Exposure"));
    assert!(shows(&app, "Saturation"));
    let _ = app.update(Message::Mq7(Mq7Event::CameraReset));
    assert_eq!(backcord_core::mq7_camera::get(), (0, 100));
    assert_eq!(
        mq7_plugins::slider_of(&app.layout.prefs, mq7_plugins::EXPOSURE),
        100
    );
    set(&mut app, Setting::On(Mq7::CameraImage, false));
}

/// A preset's sound chosen, then the preset deleted, leaves the file of a
/// place's own sound, which is in the same folder.
#[test]
fn a_preset_changed_leaves_the_files_of_place_sounds() {
    let (mut app, folder) = preview();
    let sounds = folder.path().join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&sounds).unwrap();
    std::fs::write(sounds.join("chosen-1.mp3"), b"x").unwrap();
    std::fs::write(sounds.join("chosen-2.mp3"), b"x").unwrap();
    set(
        &mut app,
        Setting::Text("sound:12345".into(), "chosen-1.mp3|ding.mp3".into()),
    );
    let _ = app.update(Message::Settings(Event::SoundPicked(
        6,
        Some(Ok(crate::layout::ChosenSound {
            file: "chosen-2.mp3".into(),
            name: "dong.mp3".into(),
        })),
    )));
    assert!(sounds.join("chosen-1.mp3").exists(), "the place's");
    assert!(sounds.join("chosen-2.mp3").exists(), "the preset's");
    let _ = app.settings_apply(Event::Pref(Pref::DeletePreset));
    assert!(sounds.join("chosen-1.mp3").exists(), "the place's");
    assert!(!sounds.join("chosen-2.mp3").exists(), "nothing chooses it");
}

/// Place Sounds lists the sounds chosen in its dialog, and Remove takes
/// one away with its file.
#[test]
fn place_sounds_lists_and_removes_a_places_sound() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mq7::PlaceSounds, true));
    dialog(&mut app, Mq7::PlaceSounds);
    assert!(shows(&app, "None chosen yet."));
    let sounds = folder.path().join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&sounds).unwrap();
    std::fs::write(sounds.join("chosen-1.mp3"), b"x").unwrap();
    set(
        &mut app,
        Setting::Text("sound:12345".into(), "chosen-1.mp3|ding.mp3".into()),
    );
    assert!(shows(&app, "12345 · ding.mp3"));
    assert_eq!(
        stored(&folder)["mq7_text"]["sound:12345"],
        "chosen-1.mp3|ding.mp3"
    );
    // Nothing to play it in the tests, but it's found for its place.
    assert!(
        crate::mq7::sound_for(&app.layout.prefs, folder.path(), Some("12345"), "r", None).is_some()
    );
    assert!(!crate::mq7::play_for(
        &app,
        "no such room",
        backcord_core::sounds::Sound::Message
    ));
    let _ = app.update(Message::Mq7(Mq7Event::SoundClear("12345".into())));
    assert!(shows(&app, "None chosen yet."));
    assert!(!sounds.join("chosen-1.mp3").exists());
    // With nothing to export, the dialog says so.
    let _ = app.update(Message::Mq7(Mq7Event::PackExport));
    assert!(shows(&app, "There's no sound to export yet."));
    assert!(stored(&folder)["mq7_text"].get("~pack_said").is_none());
}

/// Trophies count the messages sent once on, tell a tier earned, and
/// show a friend's code beside.
#[test]
fn trophies_count_messages_and_tell_a_tier_earned() {
    let (mut app, folder) = preview();
    crate::mq7::sent(&mut app);
    assert_eq!(crate::mq7::counts(&app.layout.prefs)[0], 0, "off");
    set(&mut app, Setting::On(Mq7::Trophies, true));
    for _ in 0..10 {
        crate::mq7::sent(&mut app);
    }
    assert_eq!(crate::mq7::counts(&app.layout.prefs)[0], 10);
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Trophy earned: Chatterbox (Bronze)")
    );
    assert_eq!(stored(&folder)["mq7_text"]["trophy:messages"], "10");
    // The day is counted as the window next syncs.
    let _ = app.sync();
    assert_eq!(crate::mq7::counts(&app.layout.prefs)[2], 1);
    assert_eq!(crate::mq7::count(&app.layout.prefs, crate::mq7::STREAK), 1);
    dialog(&mut app, Mq7::Trophies);
    assert!(shows(&app, "Chatterbox: Bronze (10 / 100)"));
    assert!(shows(&app, "Copy My Code"));
    set(
        &mut app,
        Setting::Text(mq7_plugins::FRIEND_CODE.into(), "BCT1 m2000".into()),
    );
    assert!(shows(
        &app,
        "Chatterbox: Bronze (10 / 100)  ·  friend: Gold (2000 / 10000)"
    ));
}

/// Taskbar Call Buttons shows nothing outside a call.
#[test]
fn the_taskbars_buttons_show_only_in_a_call() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mq7::Thumbar, true));
    assert_eq!(crate::mq7::thumbar(&app), None);
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(
        crate::desktop::Heard::Thumbar(crate::desktop::ThumbarButton::Disconnect),
    )));
}
