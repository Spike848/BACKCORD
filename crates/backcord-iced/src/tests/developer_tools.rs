//! The developer tools of `settings/pages/developer_tools_page.rs` and `developer_tools.rs`.

use backcord_core::{bot_manager, chat::Event as CoreEvent};
use serde_json::json;

use super::{preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    developer_tools::{self, Event as DeveloperToolsEvent},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        developer_tools_page::{self, DeveloperTools, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::DeveloperTools(setting)));
}

fn type_in(app: &mut App, key: &'static str, words: &str) {
    set(app, Setting::Text(key, words.to_owned()));
}

fn developer_tools(app: &mut App, event: DeveloperToolsEvent) {
    let _ = app.update(Message::DeveloperTools(event));
}

fn came(app: &mut App, key: &str, body: Result<serde_json::Value, String>) {
    app.client.apply(CoreEvent::DeveloperToolsDev {
        key: key.into(),
        body,
    });
}

fn said(app: &App, key: &str) -> String {
    developer_tools_page::text_of(&app.layout.prefs, key).to_owned()
}

/// Each is a card of Plugins in Tools, off as it starts, and its switch is
/// kept; each card's gear opens its dialog.
#[test]
fn the_developer_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in DeveloperTools::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!developer_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::DeveloperTools(Setting::On(plugin, true))),
            Some(PluginGroup::Tools)
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(developer_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mr5_on"][plugin.key()], true);
        let _ = app.update(Message::Settings(Event::Extra(Some(
            Extra::DeveloperTools(plugin),
        ))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        developer_tools_page::is_on(&kept.prefs, DeveloperTools::BotManager),
        "after a restart"
    );
}

/// Off, its buttons do nothing: no bot is added.
#[test]
fn bot_manager_off_adds_nothing() {
    let (mut app, _folder) = preview();
    type_in(&mut app, developer_tools_page::BOT_NAME, "Ghost r5");
    type_in(&mut app, developer_tools_page::BOT_COMMAND, "echo hi");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    assert_eq!(said(&app, developer_tools_page::BOTS), "");
}

/// The form adds a bot, refuses a bad one, keeps the bots but not what's
/// typed, edits and renames one, and removes it.
#[test]
fn bot_manager_adds_edits_and_removes_bots() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(DeveloperTools::BotManager, true));
    type_in(&mut app, developer_tools_page::BOT_NAME, "Form r5");
    type_in(&mut app, developer_tools_page::BOT_COMMAND, "");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    assert_eq!(
        said(&app, developer_tools::BOT_SAID),
        "a bot needs a command"
    );
    type_in(&mut app, developer_tools_page::BOT_COMMAND, "node index.js");
    type_in(&mut app, developer_tools_page::BOT_ENV, "TOKEN=secret; bad");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    assert_eq!(
        said(&app, developer_tools::BOT_SAID),
        "environment entry 2 isn't KEY=VALUE"
    );
    type_in(&mut app, developer_tools_page::BOT_ENV, "TOKEN=secret");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::DeveloperTools(DeveloperTools::BotManager),
    ))));
    assert!(shows(&app, "Start again when it crashes"));
    type_in(&mut app, developer_tools_page::BOT_RESTART, "on");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    let kept = stored(&folder)["mr5_text"].clone();
    let bots = bot_manager::specs(kept["bots"].as_str().expect("the bots"));
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0].name, "Form r5");
    assert_eq!(bots[0].env, "TOKEN=secret");
    assert!(bots[0].restart && !bots[0].autostart);
    assert!(kept.get("~bot_env").is_none(), "what's typed isn't kept");
    assert_eq!(
        said(&app, developer_tools_page::BOT_NAME),
        "",
        "the form empties"
    );
    assert!(shows(&app, "Form r5"));
    assert!(shows(&app, "node index.js · restarts on crashes"));

    // A second bot can't take its name.
    type_in(&mut app, developer_tools_page::BOT_NAME, "form R5");
    type_in(&mut app, developer_tools_page::BOT_COMMAND, "x");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    assert_eq!(
        said(&app, developer_tools::BOT_SAID),
        "another bot has that name"
    );

    // Edited and renamed, it stays one bot.
    developer_tools(
        &mut app,
        DeveloperToolsEvent::BotEdit(Some("Form r5".into())),
    );
    assert_eq!(
        said(&app, developer_tools_page::BOT_COMMAND),
        "node index.js"
    );
    assert_eq!(said(&app, developer_tools_page::BOT_RESTART), "on");
    type_in(&mut app, developer_tools_page::BOT_NAME, "Renamed r5");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    let bots = bot_manager::specs(&said(&app, developer_tools_page::BOTS));
    assert_eq!(
        bots.iter().map(|bot| bot.name.as_str()).collect::<Vec<_>>(),
        ["Renamed r5"]
    );
    developer_tools(
        &mut app,
        DeveloperToolsEvent::BotRemove("Renamed r5".into()),
    );
    assert_eq!(
        bot_manager::specs(stored(&folder)["mr5_text"]["bots"].as_str().unwrap_or("")),
        vec![]
    );
}

/// A bot started from its row runs, its output shows in the dialog, and
/// turning Bot Manager off stops it.
#[cfg(unix)]
#[test]
fn bot_manager_runs_a_bot_shows_its_output_and_stops_it_when_off() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(DeveloperTools::BotManager, true));
    type_in(&mut app, developer_tools_page::BOT_NAME, "Runner r5");
    type_in(
        &mut app,
        developer_tools_page::BOT_COMMAND,
        "echo \"ready as $BOT_TAG\"; sleep 30",
    );
    type_in(&mut app, developer_tools_page::BOT_ENV, "BOT_TAG=r5-bot");
    developer_tools(&mut app, DeveloperToolsEvent::BotSave);
    developer_tools(&mut app, DeveloperToolsEvent::BotStart("Runner r5".into()));
    assert!(bot_manager::manager().running("Runner r5"));
    assert!(
        !developer_tools::subscriptions(&app).is_empty(),
        "the watch runs while a bot does"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while bot_manager::manager()
        .lines("Runner r5", 10)
        .iter()
        .all(|line| !line.contains("ready as r5-bot"))
    {
        assert!(std::time::Instant::now() < deadline, "the bot printed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::DeveloperTools(DeveloperTools::BotManager),
    ))));
    assert!(shows(&app, "ready as r5-bot"), "its output shows");
    assert!(shows(&app, "OUTPUT OF Runner r5"));
    set(&mut app, Setting::On(DeveloperTools::BotManager, false));
    assert!(
        !bot_manager::manager().running("Runner r5"),
        "off, it stops"
    );
    bot_manager::manager().forget("Runner r5");
}

/// Without a linked account Developer Portal says so and asks nothing.
#[test]
fn developer_portal_needs_a_linked_account() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(DeveloperTools::DevPortal, true));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::DeveloperTools(DeveloperTools::DevPortal),
    ))));
    assert!(shows(
        &app,
        "Link a Discord account to manage its applications and teams."
    ));
}

/// Developer Portal lists the applications and teams Discord gives, opens
/// one, and asks for what its buttons do; a reset token is kept in memory
/// only, after a second click, and leaves the core's state.
#[test]
fn developer_portal_lists_opens_and_changes_applications_and_teams() {
    let (mut app, folder) = discord_server(0, |_, _| {});
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(DeveloperTools::DevPortal, true));
    developer_tools(&mut app, DeveloperToolsEvent::DevRefresh);
    assert_eq!(
        app.client
            .state()
            .developer_tools_dev
            .get(developer_tools::APPS),
        Some(&None)
    );
    came(
        &mut app,
        developer_tools::APPS,
        Ok(json!([
            {"id": "501", "name": "Music Bot r5", "description": "plays",
             "bot": {"id": "501", "username": "musicbot"}},
            {"id": "502", "name": "Team App r5", "team": {"id": "700", "name": "Crew"}},
        ])),
    );
    came(
        &mut app,
        developer_tools::TEAMS,
        Ok(json!([{"id": "700", "name": "Crew", "owner_user_id": "99"}])),
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::DeveloperTools(DeveloperTools::DevPortal),
    ))));
    assert!(shows(&app, "Music Bot r5"));
    assert!(shows(&app, "Team Crew"));

    developer_tools(&mut app, DeveloperToolsEvent::DevApp(Some("501".into())));
    assert_eq!(said(&app, developer_tools_page::APP_NAME), "Music Bot r5");
    assert_eq!(said(&app, developer_tools_page::BOT_USERNAME), "musicbot");
    assert!(shows(&app, "Application ID 501"));
    assert!(shows(&app, "Bot musicbot"));

    // Reset Token asks for a second click, then Discord.
    developer_tools(&mut app, DeveloperToolsEvent::DevResetToken("501".into()));
    assert!(!developer_tools::waiting());
    assert!(shows(&app, "Click again to reset"));
    developer_tools(&mut app, DeveloperToolsEvent::DevResetToken("501".into()));
    assert!(developer_tools::waiting());
    assert_eq!(
        app.client
            .state()
            .developer_tools_dev
            .get(developer_tools::ACT),
        Some(&None)
    );
    // Another change waits its turn: it'd be told the token's answer.
    developer_tools(&mut app, DeveloperToolsEvent::DevSaveApp("501".into()));
    came(
        &mut app,
        developer_tools::ACT,
        Ok(json!({"token": "MTIzNDU2.abcdef.secret-part"})),
    );
    developer_tools(&mut app, DeveloperToolsEvent::Tick);
    assert!(!developer_tools::waiting());
    assert_eq!(
        developer_tools::token_for("501").as_deref(),
        Some("MTIzNDU2.abcdef.secret-part")
    );
    assert!(
        !app.client
            .state()
            .developer_tools_dev
            .contains_key(developer_tools::ACT),
        "the token leaves the core's state"
    );
    assert!(shows(&app, "Here is the bot's new token."));
    assert!(!shows(&app, "secret-part"), "only its start shows");
    // Handed to Bot Manager's form, not kept until a bot is saved.
    developer_tools(&mut app, DeveloperToolsEvent::DevTokenToBot);
    assert_eq!(
        said(&app, developer_tools_page::BOT_ENV),
        "DISCORD_TOKEN=MTIzNDU2.abcdef.secret-part"
    );
    let kept = stored(&folder).to_string();
    assert!(!kept.contains("secret-part"), "nothing kept the token");
    developer_tools(&mut app, DeveloperToolsEvent::DevForgetToken);
    assert_eq!(developer_tools::token_for("501"), None);
    // A bot picked there takes it in place of its old one, and nothing is
    // kept until it's saved; picked again later, it has its own.
    set(&mut app, Setting::On(DeveloperTools::BotManager, true));
    type_in(
        &mut app,
        developer_tools_page::BOTS,
        &bot_manager::kept(&[bot_manager::Spec {
            name: "Handed r5".into(),
            command: "node index.js".into(),
            env: "DISCORD_TOKEN=old; LEVEL=1".into(),
            ..Default::default()
        }]),
    );
    developer_tools(
        &mut app,
        DeveloperToolsEvent::BotEdit(Some("Handed r5".into())),
    );
    assert_eq!(
        said(&app, developer_tools_page::BOT_ENV),
        "LEVEL=1; DISCORD_TOKEN=MTIzNDU2.abcdef.secret-part"
    );
    let kept = stored(&folder).to_string();
    assert!(!kept.contains("secret-part"), "nothing kept the token");
    developer_tools(&mut app, DeveloperToolsEvent::BotEdit(None));
    developer_tools(
        &mut app,
        DeveloperToolsEvent::BotEdit(Some("Handed r5".into())),
    );
    assert_eq!(
        said(&app, developer_tools_page::BOT_ENV),
        "DISCORD_TOKEN=old; LEVEL=1"
    );
    developer_tools(&mut app, DeveloperToolsEvent::BotEdit(None));

    // A refusal says why.
    type_in(&mut app, developer_tools_page::APP_NAME, "Renamed r5");
    developer_tools(&mut app, DeveloperToolsEvent::DevSaveApp("501".into()));
    came(&mut app, developer_tools::ACT, Err("Missing Access".into()));
    developer_tools(&mut app, DeveloperToolsEvent::Tick);
    assert_eq!(
        said(&app, developer_tools::DEV_SAID),
        "Discord refused it: Missing Access"
    );

    // A team opened asks for its members, who show with their roles; the
    // lists asked again after the refusal have come back.
    came(
        &mut app,
        developer_tools::TEAMS,
        Ok(json!([{"id": "700", "name": "Crew", "owner_user_id": "99"}])),
    );
    developer_tools(&mut app, DeveloperToolsEvent::DevTeam(Some("700".into())));
    assert_eq!(said(&app, developer_tools_page::TEAM_NAME), "Crew");
    let members = developer_tools::members_key("700");
    assert_eq!(
        app.client.state().developer_tools_dev.get(&members),
        Some(&None)
    );
    came(
        &mut app,
        &members,
        Ok(json!([
            {"user": {"id": "99", "username": "owner"}, "role": "admin", "membership_state": 2},
            {"user": {"id": "42", "username": "helper"}, "role": "developer", "membership_state": 1},
        ])),
    );
    assert!(shows(&app, "helper"));
    assert!(shows(&app, "Make Read-only"));

    // A new team: created, then open.
    type_in(&mut app, developer_tools_page::TEAM_NEW, "Builders");
    developer_tools(&mut app, DeveloperToolsEvent::DevCreateTeam);
    came(
        &mut app,
        developer_tools::ACT,
        Ok(json!({"id": "701", "name": "Builders"})),
    );
    developer_tools(&mut app, DeveloperToolsEvent::Tick);
    assert_eq!(said(&app, developer_tools_page::DEV_TEAM), "701");
    assert_eq!(said(&app, developer_tools::DEV_SAID), "Team created.");
    assert_eq!(
        app.client
            .state()
            .developer_tools_dev
            .get(developer_tools::APPS),
        Some(&None),
        "the lists are asked again"
    );
}

#[test]
fn an_invite_takes_a_name_or_an_old_tag_and_a_known_role() {
    assert_eq!(
        developer_tools::invite_body("@wumpus", "admin"),
        Some(json!({"username": "wumpus", "discriminator": null, "role": "admin"}))
    );
    assert_eq!(
        developer_tools::invite_body("old#0420", "read_only"),
        Some(json!({"username": "old", "discriminator": "0420", "role": "read_only"}))
    );
    assert_eq!(developer_tools::invite_body("x", "owner"), None);
    assert_eq!(developer_tools::invite_body("  ", "admin"), None);
}

#[test]
fn crashes_are_told_in_words() {
    let notice = bot_manager::Notice::Crashed {
        name: "Music".into(),
        code: Some(1),
        again_in: Some(std::time::Duration::from_secs(4)),
    };
    assert_eq!(
        developer_tools::notice_words(&notice),
        "Bot Music crashed (1); it starts again in 4 s."
    );
    assert_eq!(
        developer_tools::notice_words(&bot_manager::Notice::GaveUp {
            name: "Music".into()
        }),
        "Bot Music crashed too often and isn't started again."
    );
}
