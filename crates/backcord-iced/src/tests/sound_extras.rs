//! The plug-ins of `settings/pages/sound_extras_page.rs` and `sound_extras.rs`.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        sound_extras_page::{self, Setting, SoundExtras},
    },
    sound_extras::Event as SoundExtrasEvent,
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
    let _ = app.settings_apply(Event::Pref(Pref::SoundExtras(setting)));
}

fn dialog(app: &mut App, plugin: SoundExtras) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::SoundExtras(
        plugin,
    )))));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn they_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in SoundExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!sound_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::SoundExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(sound_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq7_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        sound_extras_page::is_on(&kept.prefs, SoundExtras::Trophies),
        "after a restart"
    );
}

/// Stream Crop's shape is chosen in its dialog and kept; only a watched
/// stream is cut, in the shape chosen.
#[test]
fn stream_crop_cuts_streams_to_the_shape_chosen() {
    let (mut app, folder) = preview();
    assert_eq!(
        crate::sound_extras::crop(&app.layout.prefs, true, false),
        None
    );
    set(&mut app, Setting::On(SoundExtras::StreamCrop, true));
    assert_eq!(
        crate::sound_extras::crop(&app.layout.prefs, true, false),
        Some(0.0)
    );
    dialog(&mut app, SoundExtras::StreamCrop);
    assert!(shows(&app, "Fill the tile"));
    interact(&mut app, |ui| {
        ui.click("21:9").expect("the shape");
    });
    assert_eq!(stored(&folder)["mq7_text"]["crop_shape"], "21:9");
    assert_eq!(
        crate::sound_extras::crop(&app.layout.prefs, true, false),
        Some(21.0 / 9.0)
    );
    assert_eq!(
        crate::sound_extras::crop(&app.layout.prefs, false, true),
        None
    );
    interact(&mut app, |ui| {
        ui.click("Cut cameras too").expect("the switch");
    });
    assert!(crate::sound_extras::crop(&app.layout.prefs, false, true).is_some());
}

/// Camera Image's sliders reach the core only while it's on, and Reset
/// puts them back.
#[test]
fn camera_image_hands_its_sliders_to_the_camera() {
    let (mut app, folder) = preview();
    set(
        &mut app,
        Setting::Text(sound_extras_page::EXPOSURE.into(), "140".into()),
    );
    set(
        &mut app,
        Setting::Text(sound_extras_page::SATURATION.into(), "0".into()),
    );
    assert_eq!(backcord_core::camera_image::get(), (0, 100), "off");
    set(&mut app, Setting::On(SoundExtras::CameraImage, true));
    assert_eq!(backcord_core::camera_image::get(), (40, 0));
    assert_eq!(stored(&folder)["mq7_text"]["exposure"], "140");
    dialog(&mut app, SoundExtras::CameraImage);
    assert!(shows(&app, "Exposure"));
    assert!(shows(&app, "Saturation"));
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::CameraReset));
    assert_eq!(backcord_core::camera_image::get(), (0, 100));
    assert_eq!(
        sound_extras_page::slider_of(&app.layout.prefs, sound_extras_page::EXPOSURE),
        100
    );
    set(&mut app, Setting::On(SoundExtras::CameraImage, false));
}

/// Camera Image's sliders are for the camera in use: another keeps its own,
/// which is back once it's chosen, and Reset leaves it.
#[test]
fn camera_image_keeps_each_cameras_own() {
    use backcord_core::{camera_image::Look, voice::Device};
    use sound_extras_page::{look_of, own_looks};
    let (mut app, folder) = preview();
    let camera = |id: &str| Device {
        id: id.into(),
        name: format!("Camera {id}"),
    };
    set(&mut app, Setting::On(SoundExtras::CameraImage, true));
    // What the sliders said before each camera had its own.
    set(
        &mut app,
        Setting::Text(sound_extras_page::EXPOSURE.into(), "120".into()),
    );
    super::change(&mut app, |state| {
        state.voice.cameras = vec![camera("one"), camera("two")];
        state.voice.camera = Some("two".into());
    });
    assert_eq!(look_of(&app.layout.prefs, Some("two")).exposure, 20);
    dialog(&mut app, SoundExtras::CameraImage);
    assert!(shows(&app, "Camera two"));
    assert!(shows(&app, "Crop"));
    assert!(!shows(&app, "Left to right"), "nothing is cropped");
    let near = Look {
        zoom: 150,
        across: 0,
        ..Look::default()
    };
    set(&mut app, Setting::Text("camera:two".into(), near.written()));
    assert!(shows(&app, "Left to right"));
    assert!(shows(&app, "150%"));
    assert_eq!(stored(&folder)["mq7_text"]["camera:two"], near.written());
    let kept = crate::layout::Layout::read(folder.path()).prefs;
    assert_eq!(look_of(&kept, Some("two")), near, "after a restart");
    // The other camera is as it was; reset, this one's stays.
    super::change(&mut app, |state| state.voice.camera = Some("one".into()));
    assert!(shows(&app, "Camera one"));
    assert!(!shows(&app, "150%"));
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::CameraReset));
    let prefs = &app.layout.prefs;
    assert!(look_of(prefs, Some("one")).at_rest());
    assert_eq!(look_of(prefs, Some("two")), near);
    assert_eq!(own_looks(prefs).len(), 2);
    set(&mut app, Setting::On(SoundExtras::CameraImage, false));
    assert!(own_looks(&app.layout.prefs).is_empty(), "off");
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
        None,
        Some(Ok(crate::layout::ChosenSound {
            file: "chosen-2.mp3".into(),
            name: "dong.mp3".into(),
            made: None,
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
    set(&mut app, Setting::On(SoundExtras::PlaceSounds, true));
    dialog(&mut app, SoundExtras::PlaceSounds);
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
        crate::sound_extras::sound_for(&app.layout.prefs, folder.path(), Some("12345"), "r", None)
            .is_some()
    );
    assert!(!crate::sound_extras::play_for(
        &app,
        "no such room",
        backcord_core::sounds::Sound::Message
    ));
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::SoundClear(
        "12345".into(),
    )));
    assert!(shows(&app, "None chosen yet."));
    assert!(!sounds.join("chosen-1.mp3").exists());
    // With nothing to export, the dialog says so.
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::PackExport));
    assert!(shows(&app, "There's no sound to export yet."));
    assert!(stored(&folder)["mq7_text"].get("~pack_said").is_none());
}

/// A word's sound is found where a message says the word whole, is listed
/// apart from the places', and goes with its file.
#[test]
fn a_words_sound_plays_for_a_message_that_says_it() {
    use crate::sound_extras::{WORD_SOUNDS, place_sounds, word_sound};
    let (mut app, folder) = preview();
    let sounds = folder.path().join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&sounds).unwrap();
    std::fs::write(sounds.join("chosen-1.mp3"), b"x").unwrap();
    std::fs::write(sounds.join("chosen-2.mp3"), b"x").unwrap();
    let kept = "dinner\tchosen-1.mp3|ding.mp3";
    set(&mut app, Setting::Text(WORD_SOUNDS.into(), kept.into()));
    let found = |app: &App, body: &str| word_sound(&app.layout.prefs, folder.path(), body);
    assert_eq!(found(&app, "dinner?"), None, "off");
    set(&mut app, Setting::On(SoundExtras::PlaceSounds, true));
    let file = Some(sounds.join("chosen-1.mp3"));
    assert_eq!(found(&app, "DINNER is ready"), file);
    assert_eq!(found(&app, "Two dinners"), None, "another word");
    assert!(
        place_sounds(&app.layout.prefs).is_empty(),
        "never in a pack"
    );
    dialog(&mut app, SoundExtras::PlaceSounds);
    assert!(shows(&app, "dinner · ding.mp3"));

    // A preset deleted leaves its file, in the same folder.
    let _ = app.update(Message::Settings(Event::SoundPicked(
        6,
        None,
        Some(Ok(crate::layout::ChosenSound {
            file: "chosen-2.mp3".into(),
            name: "dong.mp3".into(),
            made: None,
        })),
    )));
    let _ = app.settings_apply(Event::Pref(Pref::DeletePreset));
    assert!(sounds.join("chosen-1.mp3").exists(), "the word's");

    // Another file for the same word takes the first's place.
    std::fs::write(sounds.join("chosen-3.mp3"), b"x").unwrap();
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::WordCopied(
        "Dinner".into(),
        Some(Ok(crate::layout::ChosenSound {
            file: "chosen-3.mp3".into(),
            name: "gong|1.mp3".into(),
            made: None,
        })),
    )));
    assert!(!sounds.join("chosen-1.mp3").exists());
    assert!(shows(&app, "Dinner · gong 1.mp3"));
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::WordClear(
        "Dinner".into(),
    )));
    assert!(!sounds.join("chosen-3.mp3").exists());
    assert_eq!(found(&app, "dinner"), None);
}

/// Someone with a join sound who comes into this account's call is told;
/// those there already, those without one, and anyone while it's off,
/// aren't.
#[test]
fn a_friend_with_a_join_sound_is_known_as_they_come_in() {
    use crate::sound_extras::joined;
    let (mut app, folder) = preview();
    let _ = app.sync();
    let person = |id: &str| backcord_core::voice::Participant {
        id: format!("session-{id}"),
        user: id.to_owned(),
        person: id.to_owned(),
        local: false,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming: false,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let place = |app: &mut App, people: &[&str]| {
        let state = &mut app.client.app.state.voice;
        state.phase = backcord_core::voice::Phase::Connected;
        state.room = Some("lounge".into());
        state.participants = people.iter().map(|id| person(id)).collect();
    };
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::SoundUse(
        "join:7".into(),
        "mention".into(),
    )));
    assert_eq!(
        stored(&folder)["mq7_text"]["sound:join:7"],
        "=mention|A mention"
    );
    place(&mut app, &["1"]);
    assert_eq!(joined(&mut app), None);
    place(&mut app, &["1", "7"]);
    assert_eq!(joined(&mut app), None, "off");
    set(&mut app, Setting::On(SoundExtras::PlaceSounds, true));
    assert_eq!(joined(&mut app), None, "there already");
    place(&mut app, &["1"]);
    assert_eq!(joined(&mut app), None);
    place(&mut app, &["1", "7"]);
    assert_eq!(joined(&mut app).as_deref(), Some("7"));
    assert_eq!(joined(&mut app), None, "once");
    place(&mut app, &["1", "7", "9"]);
    assert_eq!(joined(&mut app), None, "none of their own");
    let _ = app.update(Message::SoundExtras(SoundExtrasEvent::SoundClear(
        "join:7".into(),
    )));
    assert!(stored(&folder)["mq7_text"].get("sound:join:7").is_none());
}

/// Trophies count the messages sent once on, tell a tier earned, and
/// show a friend's code beside.
#[test]
fn trophies_count_messages_and_tell_a_tier_earned() {
    let (mut app, folder) = preview();
    crate::sound_extras::sent(&mut app);
    assert_eq!(crate::sound_extras::counts(&app.layout.prefs)[0], 0, "off");
    set(&mut app, Setting::On(SoundExtras::Trophies, true));
    for _ in 0..10 {
        crate::sound_extras::sent(&mut app);
    }
    assert_eq!(crate::sound_extras::counts(&app.layout.prefs)[0], 10);
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Trophy earned: Chatterbox (Bronze)")
    );
    assert_eq!(stored(&folder)["mq7_text"]["trophy:messages"], "10");
    // The day is counted as the window next syncs.
    let _ = app.sync();
    assert_eq!(crate::sound_extras::counts(&app.layout.prefs)[2], 1);
    assert_eq!(
        crate::sound_extras::count(&app.layout.prefs, crate::sound_extras::STREAK),
        1
    );
    dialog(&mut app, SoundExtras::Trophies);
    assert!(shows(&app, "Chatterbox: Bronze (10 / 100)"));
    assert!(shows(&app, "Copy My Code"));
    set(
        &mut app,
        Setting::Text(sound_extras_page::FRIEND_CODE.into(), "BCT1 m2000".into()),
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
    set(&mut app, Setting::On(SoundExtras::Thumbar, true));
    assert_eq!(crate::sound_extras::thumbar(&app), None);
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(
        crate::desktop::Heard::Thumbar(crate::desktop::ThumbarButton::Disconnect),
    )));
}
