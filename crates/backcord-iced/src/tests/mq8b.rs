//! The plug-ins of `settings/pages/mq8b_plugins.rs` and `mq8b.rs`.

use backcord_core::{
    application::{Action, Navigation},
    chat::Event as CoreEvent,
};
use iced::Task;

use super::{preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    mq8b::{self, Event as Mq8bEvent, Panel},
    settings::{
        Event, PluginGroup, Pref, Section,
        mq8b_plugins::{self, Mq8b, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mq8b(setting)));
}

fn came(app: &mut App, key: &str, body: serde_json::Value) {
    app.client.apply(CoreEvent::Mq8bRead {
        key: key.into(),
        body: Ok(body),
    });
    let _ = mq8b::sync(app);
    let _ = app.sync();
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_mq8b_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq8b::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mq8b_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mq8b(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq8b_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq8b_on"][plugin.key()], true);
    }
    set(
        &mut app,
        Setting::Text(mq8b_plugins::MUSIC_VOLUME.into(), "30".into()),
    );
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq8b_plugins::is_on(&kept.prefs, Mq8b::ProfileMusic),
        "after a restart"
    );
    assert_eq!(
        mq8b_plugins::text_of(&kept.prefs, mq8b_plugins::MUSIC_VOLUME),
        "30"
    );
}

/// A text channel's menu has Channel Statistics and Conversation
/// Summaries, a server's has Server Hub, only while they're on.
#[test]
fn the_menus_offer_their_rows_only_while_on() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    assert!(mq8b::place_rows(&app, "discord:10:11", false).is_empty());
    assert!(mq8b::place_rows(&app, "discord:10", true).is_empty());
    for plugin in [Mq8b::ChannelStats, Mq8b::Summaries, Mq8b::ServerHub] {
        set(&mut app, Setting::On(plugin, true));
    }
    let labels = |rows: Vec<crate::menus::MenuRow>| -> Vec<String> {
        rows.into_iter().map(|row| row.label.into_owned()).collect()
    };
    assert_eq!(
        labels(mq8b::place_rows(&app, "discord:10:11", false)),
        ["Channel Statistics", "Conversation Summaries"]
    );
    assert!(
        mq8b::place_rows(&app, "discord:10:14", false).is_empty(),
        "a voice channel"
    );
    assert_eq!(
        labels(mq8b::place_rows(&app, "discord:10", true)),
        ["Server Hub"]
    );
    let _ = mq8b::menu_act(&mut app, "stats:discord:10:11", Task::none());
    assert!(matches!(app.mq8b.panel, Some(Panel::Stats { .. })));
    assert!(shows(&app, "Statistics of #general"));
    let _ = app.update(Message::Mq8b(Mq8bEvent::Close));
    assert!(app.mq8b.panel.is_none());
}

/// Conversation Summaries and Server Hub ask Discord, and show what it
/// answers; the hub asks for its widgets' data and its games' names next.
#[test]
fn summaries_and_the_hub_show_what_discord_answers() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = mq8b::menu_act(&mut app, "summaries:discord:10:11", Task::none());
    assert!(app.client.state().mq8b_reads.contains_key("summaries:11"));
    // Its people are named as that channel's server has them, whichever
    // channel is open.
    assert!(
        matches!(&app.mq8b.panel, Some(Panel::Summaries { guild, .. }) if guild == "10"),
        "{:?}",
        app.mq8b.panel
    );
    assert!(shows(&app, "Loading…"));
    came(
        &mut app,
        "summaries:11",
        serde_json::json!({"summaries": [{"topic": "Cats", "summ_short": "About cats.",
                                          "count": 2, "people": ["1"]}]}),
    );
    assert!(shows(&app, "About cats."));
    let _ = app.update(Message::Mq8b(Mq8bEvent::Close));

    let _ = mq8b::menu_act(&mut app, "hub:discord:10", Task::none());
    came(
        &mut app,
        "hub-profile:10",
        serde_json::json!({"description": "A test server", "member_count": 5, "online_count": 2}),
    );
    came(
        &mut app,
        "hub-space:10",
        serde_json::json!({"widgets": [
            {"id": "1", "type": "leaderboard", "requires_hydration": true,
             "default_title": "Gaming Leaderboard", "position": {"column": 0, "order": 0}},
            {"id": "2", "type": "image_text", "requires_hydration": false,
             "default_title": "Text", "config": {"text": "Welcome in"},
             "position": {"column": 0, "order": 1}},
        ]}),
    );
    assert!(app.client.state().mq8b_reads.contains_key("hub-data:10"));
    came(
        &mut app,
        "hub-data:10",
        serde_json::json!({"widgets": [{"id": "1", "data": {"entries": [
            {"user_id": "1", "rank": 1, "time_played_seconds": 7200, "application_ids": ["77"]}
        ]}}]}),
    );
    assert!(app.client.state().mq8b_reads.contains_key("hub-games:10"));
    came(
        &mut app,
        "hub-games:10",
        serde_json::json!([{"id": "77", "name": "Starfall"}]),
    );
    assert!(shows(&app, "A test server"));
    assert!(shows(&app, "2 online · 5 members"));
    assert!(shows(&app, "GAMING LEADERBOARD"));
    assert!(shows(&app, "2h 0m played · Starfall"));
    assert!(shows(&app, "Welcome in"));

    // Closed, its answers go: every server's and channel's used to stay
    // until BACKCORD closed.
    let _ = app.update(Message::Mq8b(Mq8bEvent::Close));
    assert!(
        app.client.state().mq8b_reads.is_empty(),
        "{:?}",
        app.client.state().mq8b_reads.keys()
    );
}

/// Local Roles shows on the account's own profile and name in the open
/// channel's server; Channel Preview's card shows what was read.
#[test]
fn local_roles_and_the_channel_preview_show_where_they_should() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some("discord:10:11")
    );
    set(
        &mut app,
        Setting::Text(
            format!("{}10", mq8b_plugins::ROLES),
            "Owner #e74c3c 👑, VIP".into(),
        ),
    );
    assert!(mq8b::own_name(app.ctx()).is_none(), "off");
    set(&mut app, Setting::On(Mq8b::LocalRoles, true));
    assert_eq!(
        mq8b::own_name(app.ctx()),
        Some((Some((0xe74c3c, None)), Some("👑".to_owned())))
    );
    let shown: Vec<String> = mq8b::profile_roles(app.ctx(), true)
        .into_iter()
        .map(|role| role.name)
        .collect();
    assert_eq!(shown, ["👑 Owner", "VIP"]);
    assert!(
        mq8b::profile_roles(app.ctx(), false).is_empty(),
        "only one's own"
    );

    let _ = app.update(Message::Mq8b(Mq8bEvent::Previewed(
        "discord:10:4".into(),
        vec![("Ann".into(), "hello".into(), 0)],
    )));
    assert!(
        mq8b::preview_card(app.ctx(), "discord:10:4").is_none(),
        "off"
    );
    set(&mut app, Setting::On(Mq8b::ChannelPreview, true));
    assert!(mq8b::preview_card(app.ctx(), "discord:10:4").is_some());
    assert!(
        mq8b::preview_card(app.ctx(), "discord:10:11").is_none(),
        "not the open channel"
    );
}
