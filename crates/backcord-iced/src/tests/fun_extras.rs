//! The fun and look plug-ins of `settings/pages/fun_extras_page.rs` and
//! `fun_extras.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    fun_extras::{Event as FunExtrasEvent, Panel},
    plugin_playground::Act,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        fun_extras_page::{self, FunExtras, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::FunExtras(setting)));
}

fn fun_extras(app: &mut App, event: FunExtrasEvent) {
    let _ = app.update(Message::FunExtras(event));
}

/// Each is a card of Plugins, off as it starts, its switch kept, its gear
/// opening its dialog.
#[test]
fn the_fun_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in FunExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!fun_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::FunExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(fun_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mr3_on"][plugin.key()], true);
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::FunExtras(
            plugin,
        )))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        fun_extras_page::is_on(&kept.prefs, FunExtras::IdleGames),
        "after a restart"
    );
}

/// A nudge shakes the window, but not one maximized, full screen or
/// minimized, which a move would restore, nor with Reduce motion on.
#[test]
fn a_nudge_shakes_only_a_window_free_to_move() {
    use backcord_iced_kit::widgets::motion::set_reduce_motion;
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(FunExtras::Messenger, true));
    app.shell.window = Some(iced::window::Id::unique());
    set_reduce_motion(false);
    // Each in a conversation of its own, as one nudges once in 5 seconds.
    let shakes = |app: &mut App, room: &str| {
        let _ = crate::fun_extras::alerted(app, room, &crate::messenger_skin::nudge_words());
        std::mem::take(&mut app.fun_extras.shaking)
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
    assert!(crate::shader_background::backdrop(&app).is_none());
    set(&mut app, Setting::On(FunExtras::Background, true));
    assert!(app.theme.chat.a < 0.7, "{}", app.theme.chat.a);
    assert!(crate::shader_background::backdrop(&app).is_some());
    set(
        &mut app,
        Setting::Text(fun_extras_page::FX_SHOW, "10".into()),
    );
    assert!((app.theme.chat.a - 0.9).abs() < 0.01);
    // Wholly hidden, it stands still.
    assert!(crate::shader_background::seen(&app.layout.prefs));
    set(
        &mut app,
        Setting::Text(fun_extras_page::FX_SHOW, "0".into()),
    );
    assert_eq!(app.theme.chat.a, 1.0);
    assert!(!crate::shader_background::seen(&app.layout.prefs));
    set(
        &mut app,
        Setting::Text(fun_extras_page::FX_PACK, "starfield".into()),
    );
    assert_eq!(
        crate::shader_background::pack(&app.layout.prefs),
        crate::shader_background::Pack::Starfield
    );
    set(&mut app, Setting::On(FunExtras::Background, false));
    assert_eq!(app.theme.chat.a, 1.0);
    assert!(crate::shader_background::backdrop(&app).is_none());
}

/// Follow the music is off by itself, and listens only while a background
/// that may move shows.
#[test]
fn the_background_listens_to_the_music_only_when_asked_and_shown() {
    use crate::shader_background::listens;
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    app.shell.window = Some(iced::window::Id::unique());
    app.shell.focused = true;
    set(&mut app, Setting::On(FunExtras::Background, true));
    // Drawn on the processor it moves only when asked to.
    set(
        &mut app,
        Setting::Text(fun_extras_page::FX_CPU, "slow".into()),
    );
    assert!(!listens(&app), "off unless turned on");
    let music = |on: &str| Setting::Text(fun_extras_page::FX_MUSIC, on.into());
    set(&mut app, music("on"));
    app.layout.prefs.reduce_motion = Some(false);
    assert!(listens(&app));
    let shows = |much: &str| Setting::Text(fun_extras_page::FX_SHOW, much.into());
    set(&mut app, shows("0"));
    assert!(!listens(&app), "nothing of it shows");
    set(&mut app, shows("40"));
    app.shell.minimized = true;
    assert!(!listens(&app), "minimized");
    app.shell.minimized = false;
    app.layout.prefs.reduce_motion = Some(true);
    assert!(!listens(&app), "moving pictures stand still");
    app.layout.prefs.reduce_motion = Some(false);
    set(&mut app, Setting::On(FunExtras::Background, false));
    assert!(!listens(&app));
}

/// Retro Discord adds its theme once and chooses it with its shapes;
/// off, what was there comes back, and the theme stays to pick.
#[test]
fn retro_discord_chooses_its_theme_and_gives_the_old_one_back() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let before = app.themes.chosen_id().to_owned();
    set(&mut app, Setting::On(FunExtras::Retro, true));
    let id = fun_extras_page::text_of(&app.layout.prefs, fun_extras_page::RETRO_THEME).to_owned();
    assert!(id.starts_with("custom:"), "{id}");
    assert_eq!(app.themes.chosen_id(), id);
    assert_eq!(app.theme.id, id, "shown");
    assert_eq!(app.layout.prefs.corners, Some(50));
    let kept = stored(&folder);
    assert_eq!(kept["theme"], id.as_str());
    assert_eq!(kept["custom_themes"][0]["name"], crate::retro_discord::NAME);
    set(&mut app, Setting::On(FunExtras::Retro, false));
    assert_eq!(app.themes.chosen_id(), before);
    assert_eq!(app.layout.prefs.corners, None);
    assert_eq!(app.themes.custom.len(), 1, "the theme stays in Themes");
    // On again: the same theme, not a second one.
    set(&mut app, Setting::On(FunExtras::Retro, true));
    assert_eq!(app.themes.custom.len(), 1);
    assert_eq!(app.themes.chosen_id(), id);
    set(&mut app, Setting::On(FunExtras::Retro, false));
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
    set(&mut app, Setting::On(FunExtras::Retro, true));
    assert_eq!(app.layout.prefs.colour_theme, None, "its own colours");
    set(&mut app, Setting::On(FunExtras::Retro, false));
    assert_eq!(app.layout.prefs.colour_theme, blend);
    assert_eq!(stored(&folder)["colour_theme"]["dark"], true);
    set(&mut app, Setting::On(FunExtras::Retro, true));
    assert!(app.choose_theme("discord"));
    set(&mut app, Setting::On(FunExtras::Retro, false));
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
    fun_extras(&mut app, FunExtrasEvent::Open(Panel::Idle));
    assert!(app.fun_extras.panel.is_none(), "not while off");
    set(&mut app, Setting::On(FunExtras::IdleGames, true));
    fun_extras(&mut app, FunExtrasEvent::Open(Panel::Idle));
    assert!(shows(&app, "Idle Games"));
    assert!(shows(&app, "Harvest All"));
    fun_extras(&mut app, FunExtrasEvent::Plant(0, "sunflower"));
    fun_extras(
        &mut app,
        FunExtrasEvent::IdleTab(crate::idle_games::Tab::Fishing),
    );
    fun_extras(&mut app, FunExtrasEvent::Cast);
    assert!(shows(&app, "Waiting for a bite…"));
    fun_extras(
        &mut app,
        FunExtrasEvent::IdleTab(crate::idle_games::Tab::Fireplace),
    );
    fun_extras(&mut app, FunExtrasEvent::AddLog);
    let kept = crate::idle_games::Progress::read(folder.path());
    assert_eq!(
        kept.plots[0].as_ref().map(|plot| plot.plant.as_str()),
        Some("sunflower")
    );
    assert!(kept.cast.is_some());
    assert!(kept.fire_until > 0);
    fun_extras(&mut app, FunExtrasEvent::Close);
    assert!(app.fun_extras.panel.is_none());
}

/// Plugin Playground runs the code written against the fake app, and
/// keeps it as it closes.
#[test]
fn the_playground_runs_a_plugin_against_the_fake_app() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(FunExtras::Playground, true));
    fun_extras(&mut app, FunExtrasEvent::Open(Panel::Playground));
    assert!(shows(&app, "Plugin Playground"));
    fun_extras(&mut app, FunExtrasEvent::Play(Act::Run));
    assert!(shows(&app, "loaded"), "the example's log");
    fun_extras(&mut app, FunExtrasEvent::Play(Act::Written("!ping".into())));
    fun_extras(
        &mut app,
        FunExtrasEvent::Play(Act::Feed(backcord_core::playground_sandbox::Fake::Message)),
    );
    assert!(
        app.fun_extras
            .play
            .console
            .iter()
            .any(|line| line.text.ends_with(": pong")),
        "{:?}",
        app.fun_extras.play.console
    );
    fun_extras(
        &mut app,
        FunExtrasEvent::Play(Act::Written("/hello Ann".into())),
    );
    fun_extras(&mut app, FunExtrasEvent::Play(Act::Command));
    assert!(shows(&app, "Sent to #playground: Hello, Ann!"));
    fun_extras(&mut app, FunExtrasEvent::Close);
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
    set(&mut app, Setting::On(FunExtras::Messenger, true));
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.sync();
    assert!(crate::messenger_skin::shows(
        &app.layout.prefs,
        app.client.state()
    ));
    let sections =
        crate::messenger_skin::sections(app.client.state(), &app.layout.friends_list.groups);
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
    assert!(
        crate::messenger_skin::buddy_list(app.ctx()).is_none(),
        "off"
    );
    set(&mut app, Setting::On(FunExtras::Messenger, true));
    let sections =
        crate::messenger_skin::sections(app.client.state(), &app.layout.friends_list.groups);
    assert!(!sections.is_empty(), "the preview has DMs");
    if crate::messenger_skin::shows(&app.layout.prefs, app.client.state()) {
        assert!(shows(&app, "Messenger"));
        assert!(shows(&app, "Classic List"));
    }
    // A section folds shut, kept.
    fun_extras(&mut app, FunExtrasEvent::Fold(sections[0].key(), true));
    let folds = fun_extras_page::text_of(&app.layout.prefs, fun_extras_page::MSN_FOLDS);
    assert!(crate::messenger_skin::folded(folds, &sections[0]));
    fun_extras(&mut app, FunExtrasEvent::Classic(true));
    assert!(!crate::messenger_skin::shows(
        &app.layout.prefs,
        app.client.state()
    ));
    fun_extras(&mut app, FunExtrasEvent::Classic(false));
}

/// Quitting with the dialog open keeps the code as closing it does.
#[test]
fn the_playgrounds_code_is_kept_as_backcord_quits() {
    use iced::widget::text_editor::{Action, Edit};
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(FunExtras::Playground, true));
    fun_extras(&mut app, FunExtrasEvent::Open(Panel::Playground));
    let typed = Action::Edit(Edit::Paste(std::sync::Arc::new("-- mine".to_owned())));
    fun_extras(&mut app, FunExtrasEvent::Play(Act::Edit(typed)));
    let _ = app.quit();
    let kept = stored(&folder)["mr3_text"]["play_code"].clone();
    assert!(
        kept.as_str().is_some_and(|code| code.contains("-- mine")),
        "{kept}"
    );
}

/// A buddy's DM that isn't loaded is sent the nudge all the same.
#[test]
fn a_nudge_goes_to_a_conversation_not_loaded_yet() {
    use backcord_core::chat::Command;
    let (mut app, _folder) = super::writing::in_general(0);
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    app.client.app.state.room_ready = false;
    app.client.sent.clear();
    set(&mut app, Setting::On(FunExtras::Messenger, true));
    app.client.app.state.selected = None;
    fun_extras(&mut app, FunExtrasEvent::Nudge("discord:10:11".into()));
    let sent = app.client.sent.iter();
    assert_eq!(
        sent.filter(|command| matches!(command, Command::Send { .. }))
            .count(),
        1
    );
}
