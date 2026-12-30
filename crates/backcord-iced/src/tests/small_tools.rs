//! The small tools of `settings/pages/small_tools_page.rs` and `small_tools.rs`.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        small_tools_page::{self, Setting, SmallTools},
    },
    small_tools::{Event as SmallToolsEvent, Incident},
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
    let _ = app.settings_apply(Event::Pref(Pref::SmallTools(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_small_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in SmallTools::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            small_tools_page::is_on(&app.layout.prefs, plugin),
            plugin == SmallTools::DiscordStatus,
            "{plugin:?}"
        );
        assert_eq!(
            PluginGroup::of(&Pref::SmallTools(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(small_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mp6_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        small_tools_page::is_on(&kept.prefs, SmallTools::WorldClock),
        "after a restart"
    );
}

/// Discord Status tells an incident in the notice over the conversation,
/// and its dialog says what's open; what's only for the moment isn't kept.
#[test]
fn discord_status_tells_an_incident_and_its_end() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(SmallTools::DiscordStatus, true));
    let incident = Incident {
        id: "a1".into(),
        name: "API errors".into(),
        status: "identified".into(),
    };
    let _ = app.update(Message::SmallTools(SmallToolsEvent::StatusCame(Ok(vec![
        incident,
    ]))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Discord is having problems: API errors (cause found)")
    );
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::SmallTools(
        SmallTools::DiscordStatus,
    )))));
    assert!(shows(&app, "API errors (cause found)"));
    assert!(shows(&app, "Ask Now"));
    interact(&mut app, |ui| {
        ui.click("Also tell when it's over").expect("the switch");
    });
    assert_eq!(
        stored(&folder)["mp6_text"],
        serde_json::json!({"status_over": "off"})
    );
    let _ = app.update(Message::SmallTools(SmallToolsEvent::StatusCame(Ok(
        Vec::new(),
    ))));
    assert!(shows(&app, "Discord reports no problems."));
    assert_ne!(
        app.client.state().notice.as_deref(),
        Some("Discord's problems are over."),
        "its end isn't told with that off"
    );
}

/// World Clock's places are written in its dialog and kept, and its line
/// is there only while it's on.
#[test]
fn world_clock_shows_the_places_written() {
    let (mut app, folder) = preview();
    set(
        &mut app,
        Setting::Text(small_tools_page::CLOCK_ZONES, "Tokyo +9".into()),
    );
    assert_eq!(crate::small_tools::clock(&app.layout.prefs), None, "off");
    set(&mut app, Setting::On(SmallTools::WorldClock, true));
    let line = crate::small_tools::clock(&app.layout.prefs).expect("a line");
    assert!(line.starts_with("Tokyo "), "{line}");
    assert_eq!(stored(&folder)["mp6_text"]["clock_zones"], "Tokyo +9");
    // In the title bar, where BACKCORD draws it.
    let bar = crate::window_bar::window_bar(&app).is_some();
    assert_eq!(shows(&app, &line), bar, "the bar's clock");
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::SmallTools(
        SmallTools::WorldClock,
    )))));
    assert!(shows(&app, "PLACES"));
}

/// Held by the tests that end every export or that need theirs to go on.
static EXPORTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Voice State Export's file says who speaks as their light turns, with no
/// view asked for; someone whose connection was lost says nothing.
#[test]
fn voice_state_export_follows_the_lights_without_a_view() {
    use backcord_core::voice::{Light, Participant, turn};
    let _alone = EXPORTS.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, folder, _) = super::calls::in_call();
    let (ann, bob) = (Light::from(false), Light::from(true));
    super::change(&mut app, |state| {
        let first = state.voice.participants[0].clone();
        state.voice.participants = [("ann", &ann, true), ("bob", &bob, false)]
            .map(|(name, light, connected)| Participant {
                id: name.into(),
                person: name.into(),
                user: name.into(),
                speaking: light.clone(),
                connected,
                ..first.clone()
            })
            .into();
    });
    let file = folder.path().join(crate::small_tools::VOICE_FILE);
    set(&mut app, Setting::On(SmallTools::VoiceExport, true));
    let _ = app.shell_sync();
    let speaking = || {
        let bytes = std::fs::read(&file).expect("the file");
        let said: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        ["ann", "bob"].map(|name| {
            let people = said["participants"].as_array().expect("the people");
            let person = people.iter().find(|person| person["name"] == name);
            person.expect("them")["speaking"].as_bool().expect("a word")
        })
    };
    assert_eq!(speaking(), [false, false], "bob lost their connection");
    let was = std::fs::read(&file).expect("the file");
    for on in [true, false] {
        turn([(&ann, on)]);
        crate::small_tools::voice_turned();
        assert_eq!(speaking(), [on, false]);
    }
    assert_eq!(
        std::fs::read(&file).expect("the file"),
        was,
        "word for word"
    );
    // Nothing changed: it isn't written again.
    std::fs::remove_file(&file).expect("removed");
    crate::small_tools::voice_turned();
    let _ = app.shell_sync();
    assert!(!file.exists());
    // Another light for the same person, as they join again, is followed.
    let again = Light::from(false);
    super::change(&mut app, |state| {
        state.voice.participants[0].speaking = again.clone();
    });
    let _ = app.shell_sync();
    turn([(&again, true)]);
    crate::small_tools::voice_turned();
    assert_eq!(speaking(), [true, false]);
    // Turned off, a light no longer writes it.
    set(&mut app, Setting::On(SmallTools::VoiceExport, false));
    let _ = app.shell_sync();
    let off = std::fs::read(&file).expect("the file");
    turn([(&again, false)]);
    crate::small_tools::voice_turned();
    assert_eq!(std::fs::read(&file).expect("the file"), off);
}

/// Voice State Export writes the call to its file once on, not again
/// while nothing changed, and leaves it saying no call is on.
#[test]
fn voice_state_export_writes_its_file() {
    let _alone = EXPORTS.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, folder) = preview();
    let file = folder.path().join(crate::small_tools::VOICE_FILE);
    let _ = app.shell_sync();
    assert!(!file.exists(), "nothing while it's off");
    set(&mut app, Setting::On(SmallTools::VoiceExport, true));
    let _ = app.shell_sync();
    let read = |file: &std::path::Path| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(file).expect("the file")).expect("json")
    };
    assert_eq!(read(&file)["connected"], false);
    assert_eq!(read(&file)["participants"], serde_json::json!([]));
    // Unchanged, it isn't written again.
    std::fs::remove_file(&file).expect("removed");
    let _ = app.shell_sync();
    assert!(!file.exists());
    // Another file, set in its dialog: the one before says no call is on.
    std::fs::write(&file, br#"{"connected":true}"#).expect("as in a call");
    let other = folder.path().join("overlay.json");
    set(
        &mut app,
        Setting::Text(small_tools_page::VOICE_PATH, other.display().to_string()),
    );
    let _ = app.shell_sync();
    assert_eq!(read(&other)["connected"], false);
    assert_eq!(
        stored(&folder)["mp6_text"]["voice_path"],
        other.display().to_string()
    );
    assert_eq!(read(&file)["connected"], false, "the one before");
    // BACKCORD closed in a call: the file doesn't say it goes on.
    std::fs::write(&other, br#"{"connected":true}"#).expect("as in a call");
    crate::small_tools::voice_ended();
    assert_eq!(read(&other)["connected"], false, "closed");
    // Turned off just before BACKCORD closed: what the thread hadn't written
    // yet is, though no file is exported any more.
    std::fs::write(&other, br#"{"connected":true}"#).expect("as in a call");
    crate::small_tools::voice_waits(&other, r#"{"connected":false}"#);
    crate::small_tools::voice_ended();
    assert_eq!(read(&other)["connected"], false, "turned off, then closed");
}

/// A place Voice State Export can't write to is said on its card, and what
/// was there stays.
#[test]
fn voice_state_export_says_why_it_cant_write() {
    let (mut app, folder) = preview();
    // A folder with something in it can't be replaced by a file.
    let taken = folder.path().join("taken");
    std::fs::create_dir(&taken).expect("a folder");
    std::fs::write(taken.join("in it"), b"").expect("something in it");
    set(
        &mut app,
        Setting::Text(small_tools_page::VOICE_PATH, taken.display().to_string()),
    );
    set(&mut app, Setting::On(SmallTools::VoiceExport, true));
    let _ = app.shell_sync();
    let _ = app.shell_sync();
    let said = small_tools_page::text_of(&app.layout.prefs, crate::small_tools::VOICE_WRITTEN);
    assert!(
        said.starts_with(&format!("{}: ", taken.display())),
        "{said}"
    );
    assert!(taken.join("in it").is_file());
    assert!(!folder.path().join("taken.tmp").exists());
}

/// A Spotify song's card offers its copies only with the plugin on.
#[test]
fn a_spotify_song_offers_its_copies() {
    let (mut app, _folder) = preview();
    let look = crate::profile::look::ActivityLook {
        name: "Weightless".into(),
        details: "by Marconi Union".into(),
        large: Some("https://i.scdn.co/image/ab67616d00004851abc".into()),
        link: Some("https://open.spotify.com/track/6kkwzB6hXLIONkEk9JciA6".into()),
        ..Default::default()
    };
    assert_eq!(crate::small_tools::song(&app.layout.prefs, &look), None);
    set(&mut app, Setting::On(SmallTools::SpotifyCopy, true));
    let song = crate::small_tools::song(&app.layout.prefs, &look).expect("a song");
    assert_eq!(song.words, "Marconi Union - Weightless");
    assert_eq!(song.link, look.link);
    assert_eq!(
        song.cover,
        Some((
            "https://i.scdn.co/image/ab67616d0000b273abc".into(),
            "Marconi Union - Weightless.jpg".into()
        ))
    );
    // A game's card has none.
    let game = crate::profile::look::ActivityLook {
        name: "Factorio".into(),
        large: Some("https://cdn.discordapp.com/app-assets/1/2.png".into()),
        ..Default::default()
    };
    assert_eq!(crate::small_tools::song(&app.layout.prefs, &game), None);
    let ctx = app.ctx();
    let theme = ctx.look.theme;
    let inks = crate::profile::look::Inks::new(theme, None, theme.panel);
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(340.0, 400.0),
        crate::profile::activity::activity_card_view(ctx, &look, &inks, Some(false)),
    );
    for label in ["Copy Song", "Copy Link", "Save Cover"] {
        assert!(ui.find(label).is_ok(), "{label}");
    }
}

/// Image Colour Picker: the viewer's eyedropper picks, and a click on the
/// picture then keeps the colour under it rather than zooming.
#[test]
fn the_viewer_picks_a_colour_at_a_click() {
    let (mut app, _folder) = preview();
    super::a_picture_shown(&mut app);
    set(&mut app, Setting::On(SmallTools::ColourPicker, true));
    let _ = app.update(Message::Image(crate::image_viewer::Event::Open(
        "i0".into(),
        0,
    )));
    assert!(app.client.state().viewer.is_some());
    let _ = app.update(Message::Image(crate::image_viewer::Event::SmallToolsPick));
    assert!(app.viewer.small_tools_pick.on);
    assert!(shows(
        &app,
        "Click a point of the picture to copy its colour"
    ));
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomClick(
        iced::Vector::new(10.0, -10.0),
    )));
    assert_eq!(app.viewer.small_tools_pick.picked, Some([128, 128, 128]));
    assert_eq!(app.viewer.zoom().0, 1.0, "the click didn't zoom");
    assert!(shows(&app, "#808080 copied"));
    // Dragged further than it's drawn, as before the window grew: the
    // colour is the one on screen under the pointer.
    app.viewer.small_tools_pick.picked = None;
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomIn));
    let _ = app.update(Message::Image(crate::image_viewer::Event::Pan(
        iced::Vector::new(9000.0, 0.0),
    )));
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomClick(
        iced::Vector::ZERO,
    )));
    assert_eq!(app.viewer.small_tools_pick.picked, Some([128, 128, 128]));
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomFit));
    // Outside the picture, nothing is picked anew.
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomClick(
        iced::Vector::new(9000.0, 0.0),
    )));
    assert_eq!(app.viewer.small_tools_pick.picked, Some([128, 128, 128]));
    let _ = app.update(Message::Image(crate::image_viewer::Event::Close));
    assert!(!app.viewer.small_tools_pick.on, "closed, it starts again");
}
