//! The plug-ins of `settings/pages/channel_extras_page.rs` and `channel_extras.rs`.

use backcord_core::{
    application::{Action, Navigation},
    chat::Event as CoreEvent,
};
use iced::Task;

use super::{preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    channel_extras::{self, Event as ChannelExtrasEvent, Panel},
    settings::{
        Event, PluginGroup, Pref, Section,
        channel_extras_page::{self, ChannelExtras, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::ChannelExtras(setting)));
}

fn came(app: &mut App, key: &str, body: serde_json::Value) {
    app.client.apply(CoreEvent::ChannelExtrasRead {
        key: key.into(),
        body: Ok(body),
    });
    let _ = channel_extras::sync(app);
    let _ = app.sync();
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_channel_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in ChannelExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!channel_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::ChannelExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(channel_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq8b_on"][plugin.key()], true);
    }
    set(
        &mut app,
        Setting::Text(channel_extras_page::MUSIC_VOLUME.into(), "30".into()),
    );
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        channel_extras_page::is_on(&kept.prefs, ChannelExtras::ProfileMusic),
        "after a restart"
    );
    assert_eq!(
        channel_extras_page::text_of(&kept.prefs, channel_extras_page::MUSIC_VOLUME),
        "30"
    );
}

/// A text channel's menu has Channel Statistics and Conversation
/// Summaries, a server's has Server Hub, only while they're on.
#[test]
fn the_menus_offer_their_rows_only_while_on() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    assert!(channel_extras::place_rows(&app, "discord:10:11", false).is_empty());
    assert!(channel_extras::place_rows(&app, "discord:10", true).is_empty());
    for plugin in [
        ChannelExtras::ChannelStats,
        ChannelExtras::Summaries,
        ChannelExtras::ServerHub,
    ] {
        set(&mut app, Setting::On(plugin, true));
    }
    let labels = |rows: Vec<crate::menus::MenuRow>| -> Vec<String> {
        rows.into_iter().map(|row| row.label.into_owned()).collect()
    };
    assert_eq!(
        labels(channel_extras::place_rows(&app, "discord:10:11", false)),
        ["Channel Statistics", "Conversation Summaries"]
    );
    assert!(
        channel_extras::place_rows(&app, "discord:10:14", false).is_empty(),
        "a voice channel"
    );
    assert_eq!(
        labels(channel_extras::place_rows(&app, "discord:10", true)),
        ["Server Hub"]
    );
    let _ = channel_extras::menu_act(&mut app, "stats:discord:10:11", Task::none());
    assert!(matches!(
        app.channel_extras.panel,
        Some(Panel::Stats { .. })
    ));
    assert!(shows(&app, "Statistics of #general"));
    let _ = app.update(Message::ChannelExtras(ChannelExtrasEvent::Close));
    assert!(app.channel_extras.panel.is_none());
}

/// Conversation Summaries and Server Hub ask Discord, and show what it
/// answers; the hub asks for its widgets' data and its games' names next.
#[test]
fn summaries_and_the_hub_show_what_discord_answers() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = channel_extras::menu_act(&mut app, "summaries:discord:10:11", Task::none());
    assert!(
        app.client
            .state()
            .channel_extras_reads
            .contains_key("summaries:11")
    );
    // Its people are named as that channel's server has them, whichever
    // channel is open.
    assert!(
        matches!(&app.channel_extras.panel, Some(Panel::Summaries { guild, .. }) if guild == "10"),
        "{:?}",
        app.channel_extras.panel
    );
    assert!(shows(&app, "Loading…"));
    came(
        &mut app,
        "summaries:11",
        serde_json::json!({"summaries": [{"topic": "Cats", "summ_short": "About cats.",
                                          "count": 2, "people": ["1"]}]}),
    );
    assert!(shows(&app, "About cats."));
    let _ = app.update(Message::ChannelExtras(ChannelExtrasEvent::Close));

    let _ = channel_extras::menu_act(&mut app, "hub:discord:10", Task::none());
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
    assert!(
        app.client
            .state()
            .channel_extras_reads
            .contains_key("hub-data:10")
    );
    came(
        &mut app,
        "hub-data:10",
        serde_json::json!({"widgets": [{"id": "1", "data": {"entries": [
            {"user_id": "1", "rank": 1, "time_played_seconds": 7200, "application_ids": ["77"]}
        ]}}]}),
    );
    assert!(
        app.client
            .state()
            .channel_extras_reads
            .contains_key("hub-games:10")
    );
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
    let _ = app.update(Message::ChannelExtras(ChannelExtrasEvent::Close));
    assert!(
        app.client.state().channel_extras_reads.is_empty(),
        "{:?}",
        app.client.state().channel_extras_reads.keys()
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
            format!("{}10", channel_extras_page::ROLES),
            "Owner #e74c3c 👑, VIP".into(),
        ),
    );
    assert!(channel_extras::own_name(app.ctx()).is_none(), "off");
    set(&mut app, Setting::On(ChannelExtras::LocalRoles, true));
    assert_eq!(
        channel_extras::own_name(app.ctx()),
        Some((Some((0xe74c3c, None)), Some("👑".to_owned())))
    );
    let shown: Vec<String> = channel_extras::profile_roles(app.ctx(), true)
        .into_iter()
        .map(|role| role.name)
        .collect();
    assert_eq!(shown, ["👑 Owner", "VIP"]);
    assert!(
        channel_extras::profile_roles(app.ctx(), false).is_empty(),
        "only one's own"
    );

    let _ = app.update(Message::ChannelExtras(ChannelExtrasEvent::Previewed(
        "discord:10:4".into(),
        vec![("Ann".into(), "hello".into(), 0)],
    )));
    assert!(
        channel_extras::preview_card(app.ctx(), "discord:10:4").is_none(),
        "off"
    );
    set(&mut app, Setting::On(ChannelExtras::ChannelPreview, true));
    assert!(channel_extras::preview_card(app.ctx(), "discord:10:4").is_some());
    assert!(
        channel_extras::preview_card(app.ctx(), "discord:10:11").is_none(),
        "not the open channel"
    );
}

/// Undo Moderation Actions: once Discord took a role away, the bar says it
/// with Undo for a while and the server's menu keeps it; undone, both go.
#[test]
fn the_bar_and_the_servers_menu_undo_what_was_done() {
    use backcord_core::chat::{Command, DiscordCommand, MemberChange, PacedStep};
    use channel_extras::Event as Extras;

    let role = |add| MemberChange::Role {
        role: "20".into(),
        add,
    };
    let step = |add| PacedStep::Member {
        server: "discord:10".into(),
        user: "4".into(),
        change: role(add),
    };
    let take = |app: &mut App| {
        app.client.dispatch(Action::ChangeMember {
            place: "discord:10".into(),
            user: "4".into(),
            change: role(false),
        });
        app.client.apply(CoreEvent::ChangesMade {
            went: vec![step(false)],
            failed: vec![],
        });
        let _ = app.sync();
    };
    let (mut app, _folder) = preview();
    crate::tests::install_fonts();
    app.client.app = backcord_core::application::member_server(&["30"]);
    // The workspace shows, as while previewing, not the sign-in screen.
    app.client.app.state.preview = true;
    take(&mut app);
    assert!(!shows(&app, "Dave: role Crew taken away"), "off");

    set(&mut app, Setting::On(ChannelExtras::ModUndo, true));
    take(&mut app);
    assert!(shows(&app, "Dave: role Crew taken away"));
    let rows = channel_extras::place_rows(&app, "discord:10", true);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "Undo: Dave: role Crew taken away");
    super::interact(&mut app, |ui| {
        ui.click("Undo").expect("the bar's button");
    });
    let given = app.client.sent.iter().any(|command| {
        matches!(command, Command::Discord(DiscordCommand::Paced { steps, .. })
            if *steps == [step(true)])
    });
    assert!(given, "the role goes back");
    assert!(!shows(&app, "Dave: role Crew taken away"));
    assert!(channel_extras::place_rows(&app, "discord:10", true).is_empty());

    // Its time over, or closed, the menu still has it.
    take(&mut app);
    let id = app.client.app.last_mod_done(None).expect("one more").id;
    let gone = crate::mod_undo::Event::Gone(id);
    let _ = app.update(Message::ChannelExtras(Extras::ModUndo(gone)));
    assert!(!shows(&app, "Dave: role Crew taken away"));
    let key = channel_extras::place_rows(&app, "discord:10", true)[0]
        .key
        .clone();
    let _ = channel_extras::menu_act(&mut app, &key, Task::none());
    assert!(app.client.app.last_mod_done(None).is_none());
}

/// Channel Health lists the text channels by their newest message and says
/// what isn't known, asking for nothing but what BACKCORD knows.
#[test]
fn channel_health_tells_dead_channels_from_live_ones() {
    use backcord_core::backcord_discord::message::snowflake_at;
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let (mut app, _folder) = discord_server(0, |_, _| {});
    assert!(channel_extras::place_rows(&app, "discord:10", true).is_empty());
    set(&mut app, Setting::On(ChannelExtras::ChannelHealth, true));
    let rows = channel_extras::place_rows(&app, "discord:10", true);
    assert_eq!(rows[0].label, "Channel Health");
    let _ = channel_extras::menu_act(&mut app, &rows[0].key, Task::none());
    assert!(shows(&app, "Channel health of Test"));
    assert!(shows(&app, "Loading…"));
    let now = backcord_core::clock::now_ms();
    let newest = |days: u64| snowflake_at(now - days * DAY).to_string();
    came(
        &mut app,
        "newest:10",
        serde_json::json!({"11": newest(120), "14": newest(1)}),
    );
    assert!(shows(&app, "WHAT CAN'T BE KNOWN"));

    // The rows themselves, whichever of them are in view.
    let rows = |came: serde_json::Value, seen: &[(&str, u64)], noted: bool| {
        let rooms = &app.client.state().rooms;
        let seen = seen.iter().map(|(room, at)| ((*room).to_owned(), *at));
        let lines = crate::channel_health::lines(
            crate::channel_health::channels(rooms.iter().map(|room| &**room), "10"),
            Some(&Some(Ok(came))),
            &seen.collect(),
            noted,
            now,
        );
        let words = lines.into_iter().map(|line| match line.under {
            Some(under) => format!("{}: {under}", line.words),
            None => line.words,
        });
        words.collect::<Vec<_>>()
    };
    let has = |rows: &[String], words: &str| rows.iter().any(|row| row.contains(words));
    let old = rows(serde_json::json!({"11": newest(120)}), &[], false);
    assert!(has(&old, "for 90 days or more: 1 of 1"), "{old:?}");
    assert!(has(&old, "NO MESSAGES FOR 90 DAYS OR MORE"));
    assert!(has(&old, "#general: Last message: "));
    assert!(has(&old, "120 days ago"));
    assert!(has(&old, "Lounge: Never seen in use"));
    assert!(has(&old, "so voice channels aren't noted"));
    let live = rows(
        serde_json::json!({"11": newest(2)}),
        &[("discord:10:14", now - 3 * DAY)],
        true,
    );
    assert!(has(&live, "for 90 days or more: 0 of 1"), "{live:?}");
    assert!(has(&live, "THE LAST 30 DAYS"));
    assert!(has(&live, "Lounge: Last seen in use: "));
    assert!(has(&live, "3 days ago"));
    assert!(!has(&live, "so voice channels aren't noted"));
    // Nobody ever wrote: it counts from when it was made, years ago here.
    let never = rows(serde_json::json!({}), &[], true);
    assert!(has(&never, "#general: No message known. Channel made: "));
    assert!(has(&never, "for 90 days or more: 1 of 1"));
}
