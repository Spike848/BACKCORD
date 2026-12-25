//! The small tools of `settings/pages/mp6_plugins.rs` and `mp6.rs`.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    mp6::{Event as Mp6Event, Incident},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mp6_plugins::{self, Mp6, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mp6(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_small_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mp6::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            mp6_plugins::is_on(&app.layout.prefs, plugin),
            plugin == Mp6::DiscordStatus,
            "{plugin:?}"
        );
        assert_eq!(
            PluginGroup::of(&Pref::Mp6(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mp6_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mp6_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mp6_plugins::is_on(&kept.prefs, Mp6::WorldClock),
        "after a restart"
    );
}

/// Discord Status tells an incident in the notice over the conversation,
/// and its dialog says what's open; what's only for the moment isn't kept.
#[test]
fn discord_status_tells_an_incident_and_its_end() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mp6::DiscordStatus, true));
    let incident = Incident {
        id: "a1".into(),
        name: "API errors".into(),
        status: "identified".into(),
    };
    let _ = app.update(Message::Mp6(Mp6Event::StatusCame(Ok(vec![incident]))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Discord is having problems: API errors (cause found)")
    );
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mp6(
        Mp6::DiscordStatus,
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
    let _ = app.update(Message::Mp6(Mp6Event::StatusCame(Ok(Vec::new()))));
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
        Setting::Text(mp6_plugins::CLOCK_ZONES, "Tokyo +9".into()),
    );
    assert_eq!(crate::mp6::clock(&app.layout.prefs), None, "off");
    set(&mut app, Setting::On(Mp6::WorldClock, true));
    let line = crate::mp6::clock(&app.layout.prefs).expect("a line");
    assert!(line.starts_with("Tokyo "), "{line}");
    assert_eq!(stored(&folder)["mp6_text"]["clock_zones"], "Tokyo +9");
    // In the title bar, where BACKCORD draws it.
    let bar = crate::window_bar::window_bar(&app).is_some();
    assert_eq!(shows(&app, &line), bar, "the bar's clock");
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mp6(
        Mp6::WorldClock,
    )))));
    assert!(shows(&app, "PLACES"));
}

/// Voice State Export writes the call to its file once on, not again
/// while nothing changed, and leaves it saying no call is on.
#[test]
fn voice_state_export_writes_its_file() {
    let (mut app, folder) = preview();
    let file = folder.path().join(crate::mp6::VOICE_FILE);
    let _ = app.shell_sync();
    assert!(!file.exists(), "nothing while it's off");
    set(&mut app, Setting::On(Mp6::VoiceExport, true));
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
        Setting::Text(mp6_plugins::VOICE_PATH, other.display().to_string()),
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
    crate::mp6::voice_ended();
    assert_eq!(read(&other)["connected"], false, "closed");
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
    assert_eq!(crate::mp6::song(&app.layout.prefs, &look), None);
    set(&mut app, Setting::On(Mp6::SpotifyCopy, true));
    let song = crate::mp6::song(&app.layout.prefs, &look).expect("a song");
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
    assert_eq!(crate::mp6::song(&app.layout.prefs, &game), None);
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
    set(&mut app, Setting::On(Mp6::ColourPicker, true));
    let _ = app.update(Message::Image(crate::image_viewer::Event::Open(
        "i0".into(),
        0,
    )));
    assert!(app.client.state().viewer.is_some());
    let _ = app.update(Message::Image(crate::image_viewer::Event::Mp6Pick));
    assert!(app.viewer.mp6_pick.on);
    assert!(shows(
        &app,
        "Click a point of the picture to copy its colour"
    ));
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomClick(
        iced::Vector::new(10.0, -10.0),
    )));
    assert_eq!(app.viewer.mp6_pick.picked, Some([128, 128, 128]));
    assert_eq!(app.viewer.zoom().0, 1.0, "the click didn't zoom");
    assert!(shows(&app, "#808080 copied"));
    // Outside the picture, nothing is picked anew.
    let _ = app.update(Message::Image(crate::image_viewer::Event::ZoomClick(
        iced::Vector::new(9000.0, 0.0),
    )));
    assert_eq!(app.viewer.mp6_pick.picked, Some([128, 128, 128]));
    let _ = app.update(Message::Image(crate::image_viewer::Event::Close));
    assert!(!app.viewer.mp6_pick.on, "closed, it starts again");
}
