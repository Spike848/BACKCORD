//! The fun and look plug-ins of `settings/pages/mr3_plugins.rs` and
//! `mr3.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    mr3::{Event as Mr3Event, Panel},
    mr3_play::Act,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mr3_plugins::{self, Mr3, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mr3(setting)));
}

fn mr3(app: &mut App, event: Mr3Event) {
    let _ = app.update(Message::Mr3(event));
}

/// Each is a card of Plugins, off as it starts, its switch kept, its gear
/// opening its dialog.
#[test]
fn the_mr3_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mr3::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mr3_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mr3(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mr3_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mr3_on"][plugin.key()], true);
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr3(plugin)))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mr3_plugins::is_on(&kept.prefs, Mr3::IdleGames),
        "after a restart"
    );
}

/// A nudge shakes the window, but not one maximized, full screen or
/// minimized, which a move would restore, nor with Reduce motion on.
#[test]
fn a_nudge_shakes_only_a_window_free_to_move() {
    use backcord_iced_kit::widgets::motion::set_reduce_motion;
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mr3::Messenger, true));
    app.shell.window = Some(iced::window::Id::unique());
    set_reduce_motion(false);
    // Each in a conversation of its own, as one nudges once in 5 seconds.
    let shakes = |app: &mut App, room: &str| {
        let _ = crate::mr3::alerted(app, room, &crate::mr3_msn::nudge_words());
        std::mem::take(&mut app.mr3.shaking)
    };
    assert!(shakes(&mut app, "a"));
    app.shell.maximized = true;
    assert!(!app.can_shake() && !shakes(&mut app, "b"), "maximized");
    app.shell.maximized = false;
    app.shell.full_screen = true;
    assert!(!shakes(&mut app, "c"), "full screen");
    app.shell.full_screen = false;
    app.shell.minimized = true;
    assert!(!shakes(&mut app, "d"), "minimized");
    app.shell.minimized = false;
    set_reduce_motion(true);
    assert!(!shakes(&mut app, "e"), "Reduce motion");
    set_reduce_motion(false);
    assert!(shakes(&mut app, "f"));
}

/// Animated Background makes the grounds see-through and draws under the
/// window; off, the grounds are solid again.
#[test]
fn the_animated_background_shows_through_the_grounds() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    assert_eq!(app.theme.chat.a, 1.0);
    assert!(crate::mr3_fx::backdrop(&app).is_none());
    set(&mut app, Setting::On(Mr3::Background, true));
    assert!(app.theme.chat.a < 0.7, "{}", app.theme.chat.a);
    assert!(crate::mr3_fx::backdrop(&app).is_some());
    set(&mut app, Setting::Text(mr3_plugins::FX_SHOW, "10".into()));
    assert!((app.theme.chat.a - 0.9).abs() < 0.01);
    set(
        &mut app,
        Setting::Text(mr3_plugins::FX_PACK, "starfield".into()),
    );
    assert_eq!(
        crate::mr3_fx::pack(&app.layout.prefs),
        crate::mr3_fx::Pack::Starfield
    );
    set(&mut app, Setting::On(Mr3::Background, false));
    assert_eq!(app.theme.chat.a, 1.0);
    assert!(crate::mr3_fx::backdrop(&app).is_none());
}

/// Retro Discord adds its theme once and chooses it with its shapes;
/// off, what was there comes back, and the theme stays to pick.
#[test]
fn retro_discord_chooses_its_theme_and_gives_the_old_one_back() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let before = app.themes.chosen_id().to_owned();
    set(&mut app, Setting::On(Mr3::Retro, true));
    let id = mr3_plugins::text_of(&app.layout.prefs, mr3_plugins::RETRO_THEME).to_owned();
    assert!(id.starts_with("custom:"), "{id}");
    assert_eq!(app.themes.chosen_id(), id);
    assert_eq!(app.theme.id, id, "shown");
    assert_eq!(app.layout.prefs.corners, Some(50));
    let kept = stored(&folder);
    assert_eq!(kept["theme"], id.as_str());
    assert_eq!(kept["custom_themes"][0]["name"], crate::mr3_retro::NAME);
    set(&mut app, Setting::On(Mr3::Retro, false));
    assert_eq!(app.themes.chosen_id(), before);
    assert_eq!(app.layout.prefs.corners, None);
    assert_eq!(app.themes.custom.len(), 1, "the theme stays in Themes");
    // On again: the same theme, not a second one.
    set(&mut app, Setting::On(Mr3::Retro, true));
    assert_eq!(app.themes.custom.len(), 1);
    assert_eq!(app.themes.chosen_id(), id);
    set(&mut app, Setting::On(Mr3::Retro, false));
}

/// Retro Discord turned off gives back the color theme it was shown in
/// place of; with another theme chosen meanwhile that one stays, and the
/// corners and avatars still go back.
#[test]
fn retro_discord_gives_back_the_color_theme_and_the_shapes() {
    use crate::settings::{ThemeEvent, appearance_event, colour_themes::Event as Blend};
    let (mut app, folder) = preview();
    open(&mut app, Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::Blend(Blend::Ready(11))));
    let blend = app.layout.prefs.colour_theme.clone();
    assert!(blend.is_some());
    set(&mut app, Setting::On(Mr3::Retro, true));
    assert_eq!(app.layout.prefs.colour_theme, None, "its own colours");
    set(&mut app, Setting::On(Mr3::Retro, false));
    assert_eq!(app.layout.prefs.colour_theme, blend);
    assert_eq!(stored(&folder)["colour_theme"]["dark"], true);
    set(&mut app, Setting::On(Mr3::Retro, true));
    assert!(app.choose_theme("discord"));
    set(&mut app, Setting::On(Mr3::Retro, false));
    assert_eq!(app.themes.chosen_id(), "discord", "chosen since");
    assert_eq!(app.layout.prefs.colour_theme, None);
    assert_eq!(app.layout.prefs.corners, None);
    assert_eq!(app.layout.prefs.round, None);
}

/// Idle Games' panel opens only while it's on, plants and fishes, and
/// keeps its progress in its file.
#[test]
fn idle_games_play_and_keep_their_progress() {
    let (mut app, folder) = preview();
    mr3(&mut app, Mr3Event::Open(Panel::Idle));
    assert!(app.mr3.panel.is_none(), "not while off");
    set(&mut app, Setting::On(Mr3::IdleGames, true));
    mr3(&mut app, Mr3Event::Open(Panel::Idle));
    assert!(shows(&app, "Idle Games"));
    assert!(shows(&app, "Harvest All"));
    mr3(&mut app, Mr3Event::Plant(0, "sunflower"));
    mr3(&mut app, Mr3Event::IdleTab(crate::mr3_idle::Tab::Fishing));
    mr3(&mut app, Mr3Event::Cast);
    assert!(shows(&app, "Waiting for a bite…"));
    mr3(&mut app, Mr3Event::IdleTab(crate::mr3_idle::Tab::Fireplace));
    mr3(&mut app, Mr3Event::AddLog);
    let kept = crate::mr3_idle::Progress::read(folder.path());
    assert_eq!(
        kept.plots[0].as_ref().map(|plot| plot.plant.as_str()),
        Some("sunflower")
    );
    assert!(kept.cast.is_some());
    assert!(kept.fire_until > 0);
    mr3(&mut app, Mr3Event::Close);
    assert!(app.mr3.panel.is_none());
}

/// Plugin Playground runs the code written against the fake app, and
/// keeps it as it closes.
#[test]
fn the_playground_runs_a_plugin_against_the_fake_app() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mr3::Playground, true));
    mr3(&mut app, Mr3Event::Open(Panel::Playground));
    assert!(shows(&app, "Plugin Playground"));
    mr3(&mut app, Mr3Event::Play(Act::Run));
    assert!(shows(&app, "loaded"), "the example's log");
    mr3(&mut app, Mr3Event::Play(Act::Written("!ping".into())));
    mr3(
        &mut app,
        Mr3Event::Play(Act::Feed(backcord_core::mr3_playground::Fake::Message)),
    );
    assert!(
        app.mr3
            .play
            .console
            .iter()
            .any(|line| line.text.ends_with(": pong")),
        "{:?}",
        app.mr3.play.console
    );
    mr3(&mut app, Mr3Event::Play(Act::Written("/hello Ann".into())));
    mr3(&mut app, Mr3Event::Play(Act::Command));
    assert!(shows(&app, "Sent to #playground: Hello, Ann!"));
    mr3(&mut app, Mr3Event::Close);
    let kept = stored(&folder);
    assert!(
        kept["mr3_text"]["play_code"]
            .as_str()
            .is_some_and(|code| code.contains("backcord.on")),
        "the code is kept"
    );
}

/// Messenger Skin's buddies are rows of the channels' list, which F6 goes to.
#[test]
fn f6_reaches_the_messenger_skins_buddies() {
    use crate::widgets::press::{Listed, Role};
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mr3::Messenger, true));
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.sync();
    assert!(crate::mr3_msn::shows(&app.layout.prefs, app.client.state()));
    let sections = crate::mr3_msn::sections(app.client.state(), &app.layout.friends_list.groups);
    let first = &sections[0].buddies[0].name;
    assert!(super::keyed(&app).iter().any(|(words, role, _)| {
        words == first
            && matches!(
                role,
                Role::Row {
                    list: Listed::Channels,
                    ..
                }
            )
    }));
}

/// Messenger Skin lists the DMs as buddies in Direct Messages, and goes
/// back to the classic list when asked.
#[test]
fn the_messenger_skin_lists_buddies_in_place_of_the_dms() {
    let (mut app, _folder) = preview();
    assert!(crate::mr3_msn::buddy_list(app.ctx()).is_none(), "off");
    set(&mut app, Setting::On(Mr3::Messenger, true));
    let sections = crate::mr3_msn::sections(app.client.state(), &app.layout.friends_list.groups);
    assert!(!sections.is_empty(), "the preview has DMs");
    if crate::mr3_msn::shows(&app.layout.prefs, app.client.state()) {
        assert!(shows(&app, "Messenger"));
        assert!(shows(&app, "Classic List"));
    }
    // A section folds shut, kept.
    mr3(&mut app, Mr3Event::Fold(sections[0].key(), true));
    let folds = mr3_plugins::text_of(&app.layout.prefs, mr3_plugins::MSN_FOLDS);
    assert!(crate::mr3_msn::folded(folds, &sections[0]));
    mr3(&mut app, Mr3Event::Classic(true));
    assert!(!crate::mr3_msn::shows(
        &app.layout.prefs,
        app.client.state()
    ));
    mr3(&mut app, Mr3Event::Classic(false));
}
