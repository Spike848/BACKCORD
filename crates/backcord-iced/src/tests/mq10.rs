//! The look and access plug-ins of `settings/pages/mq10_plugins.rs` and
//! `mq10.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    mq10::Event as Mq10Event,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq10_plugins::{self, Mq10, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mq10(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, with its
/// dialog, and its switch is kept.
#[test]
fn the_look_and_access_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq10::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mq10_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mq10(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq10_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq10_on"][plugin.key()], true);
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq10(plugin)))));
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq10_plugins::is_on(&kept.prefs, Mq10::Controller),
        "after a restart"
    );
}

/// Nitro Client Themes tints the window's grounds with the preset chosen
/// and lets its gradient through them; off, the theme is as it was.
#[test]
fn a_nitro_client_theme_tints_the_window_and_goes() {
    let (mut app, folder) = preview();
    let before = app.theme.clone();
    set(
        &mut app,
        Setting::Text(mq10_plugins::NITRO_PRESET, "18".into()),
    );
    assert_eq!(app.theme, before, "off, nothing changes");
    set(&mut app, Setting::On(Mq10::NitroThemes, true));
    assert_eq!(
        crate::mq10::nitro(&app.layout.prefs).map(|preset| preset.name),
        Some("Neon Nights")
    );
    assert_ne!(app.theme.chat, before.chat, "tinted");
    assert!(app.theme.chat.a < 1.0, "the gradient shows through");
    assert!(app.theme_solid.chat.a > 0.99, "solid where it must be");
    assert!(crate::mq10::backdrop(&app).is_some());
    assert_eq!(stored(&folder)["mq10_text"]["nitro_preset"], "18");
    // Another preset with no switch turned, as the account's own comes from
    // Discord, tints the theme too.
    let neon = app.theme.chat;
    let text = &mut app.layout.prefs.mq10_text;
    text.insert(mq10_plugins::NITRO_PRESET.to_owned(), "11".into());
    let _ = app.sync();
    assert_ne!(app.theme.chat, neon, "tinted again");
    // Settings Theme draws the same gradient behind Settings.
    set(&mut app, Setting::On(Mq10::SettingsTheme, true));
    assert!(crate::mq10::settings_ground(app.ctx()).is_some());
    open(&mut app, Section::Appearance);
    set(&mut app, Setting::On(Mq10::NitroThemes, false));
    assert_eq!(app.theme, before, "as it was");
    assert!(crate::mq10::backdrop(&app).is_none());
}

/// High Contrast Focus rings what has the keys in the colour written, and
/// lets go when it's off.
#[test]
fn high_contrast_focus_sets_the_ring() {
    let (mut app, _folder) = preview();
    set(
        &mut app,
        Setting::Text(mq10_plugins::FOCUS_COLOUR, "#00ff00".into()),
    );
    set(
        &mut app,
        Setting::Text(mq10_plugins::FOCUS_WIDTH, "4".into()),
    );
    assert_eq!(crate::mq10::wanted_ring(&app.layout.prefs), None, "off");
    set(&mut app, Setting::On(Mq10::FocusRing, true));
    let (colour, width) = crate::mq10::wanted_ring(&app.layout.prefs).expect("on");
    assert_eq!(colour.into_rgba8(), [0, 0xff, 0, 0xff]);
    assert!((width - 4.0).abs() < 0.01);
    // The kit's ring as this test's thread set it: the others' don't turn it.
    assert!(backcord_iced_kit::mq10_focus::ring().is_some());
    set(&mut app, Setting::On(Mq10::FocusRing, false));
    assert_eq!(crate::mq10::wanted_ring(&app.layout.prefs), None);
}

/// Wallpaper Colours takes the accent from the colour found in the
/// picture written, and the theme's own comes back when it's off.
#[test]
fn wallpaper_colours_take_the_accent_from_the_picture() {
    let (mut app, folder) = preview();
    let before = app.theme.accent;
    let picture = folder.path().join("wall.json");
    std::fs::write(
        &picture,
        br##"{"colors": {"primary": {"dark": "#2a9d4a", "light": "#2a9d4a"}}}"##,
    )
    .unwrap();
    set(
        &mut app,
        Setting::Text(mq10_plugins::WALL_SOURCE, picture.display().to_string()),
    );
    set(&mut app, Setting::On(Mq10::WallpaperColours, true));
    let _ = app.update(Message::Mq10(Mq10Event::WallLooked(picture.clone(), None)));
    let _ = app.update(Message::Mq10(Mq10Event::WallCame(picture, Some(0x2a9d4a))));
    assert_eq!(crate::mq10::wall_colour(), Some(0x2a9d4a));
    let [r, g, b, _] = app.theme.accent.into_rgba8();
    assert!(g > r && g > b, "a green accent, not {:?}", (r, g, b));
    set(&mut app, Setting::On(Mq10::WallpaperColours, false));
    assert_eq!(crate::mq10::wall_colour(), None);
    assert_eq!(app.theme.accent, before, "the theme's own again");
}

/// Controller Navigation does nothing while off or while the window is
/// behind others.
#[test]
fn a_controller_acts_only_when_on_and_in_front() {
    let (mut app, _folder) = preview();
    app.shell.focused = true;
    let muted = app.account.muted;
    let _ = app.update(Message::Mq10(Mq10Event::Pad(crate::mq10_pad::X)));
    assert_eq!(app.account.muted, muted, "off");
    set(&mut app, Setting::On(Mq10::Controller, true));
    app.shell.focused = false;
    let _ = app.update(Message::Mq10(Mq10Event::Pad(crate::mq10_pad::X)));
    assert_eq!(app.account.muted, muted, "behind others");
}
