//! The developer tools of `settings/pages/mr5_plugins.rs` and `mr5.rs`.

use backcord_core::{chat::Event as CoreEvent, mr5_bots};
use serde_json::json;

use super::{preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    mr5::{self, Event as Mr5Event},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mr5_plugins::{self, Mr5, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mr5(setting)));
}

fn type_in(app: &mut App, key: &'static str, words: &str) {
    set(app, Setting::Text(key, words.to_owned()));
}

fn mr5(app: &mut App, event: Mr5Event) {
    let _ = app.update(Message::Mr5(event));
}

fn came(app: &mut App, key: &str, body: Result<serde_json::Value, String>) {
    app.client.apply(CoreEvent::Mr5Dev {
        key: key.into(),
        body,
    });
}

fn said(app: &App, key: &str) -> String {
    mr5_plugins::text_of(&app.layout.prefs, key).to_owned()
}

/// Each is a card of Plugins in Tools, off as it starts, and its switch is
/// kept; each card's gear opens its dialog.
#[test]
fn the_developer_tools_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mr5::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mr5_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mr5(Setting::On(plugin, true))),
            Some(PluginGroup::Tools)
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mr5_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mr5_on"][plugin.key()], true);
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr5(plugin)))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mr5_plugins::is_on(&kept.prefs, Mr5::BotManager),
        "after a restart"
    );
}

/// Off, its buttons do nothing: no bot is added.
#[test]
fn bot_manager_off_adds_nothing() {
    let (mut app, _folder) = preview();
    type_in(&mut app, mr5_plugins::BOT_NAME, "Ghost r5");
    type_in(&mut app, mr5_plugins::BOT_COMMAND, "echo hi");
    mr5(&mut app, Mr5Event::BotSave);
    assert_eq!(said(&app, mr5_plugins::BOTS), "");
}

/// The form adds a bot, refuses a bad one, keeps the bots but not what's
/// typed, edits and renames one, and removes it.
#[test]
fn bot_manager_adds_edits_and_removes_bots() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(Mr5::BotManager, true));
    type_in(&mut app, mr5_plugins::BOT_NAME, "Form r5");
    type_in(&mut app, mr5_plugins::BOT_COMMAND, "");
    mr5(&mut app, Mr5Event::BotSave);
    assert_eq!(said(&app, mr5::BOT_SAID), "a bot needs a command");
    type_in(&mut app, mr5_plugins::BOT_COMMAND, "node index.js");
    type_in(&mut app, mr5_plugins::BOT_ENV, "TOKEN=secret; bad");
    mr5(&mut app, Mr5Event::BotSave);
    assert_eq!(
        said(&app, mr5::BOT_SAID),
        "environment entry 2 isn't KEY=VALUE"
    );
    type_in(&mut app, mr5_plugins::BOT_ENV, "TOKEN=secret");
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr5(
        Mr5::BotManager,
    )))));
    assert!(shows(&app, "Start again when it crashes"));
    type_in(&mut app, mr5_plugins::BOT_RESTART, "on");
    mr5(&mut app, Mr5Event::BotSave);
    let kept = stored(&folder)["mr5_text"].clone();
    let bots = mr5_bots::specs(kept["bots"].as_str().expect("the bots"));
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0].name, "Form r5");
    assert_eq!(bots[0].env, "TOKEN=secret");
    assert!(bots[0].restart && !bots[0].autostart);
    assert!(kept.get("~bot_env").is_none(), "what's typed isn't kept");
    assert_eq!(said(&app, mr5_plugins::BOT_NAME), "", "the form empties");
    assert!(shows(&app, "Form r5"));
    assert!(shows(&app, "node index.js · restarts on crashes"));

    // A second bot can't take its name.
    type_in(&mut app, mr5_plugins::BOT_NAME, "form R5");
    type_in(&mut app, mr5_plugins::BOT_COMMAND, "x");
    mr5(&mut app, Mr5Event::BotSave);
    assert_eq!(said(&app, mr5::BOT_SAID), "another bot has that name");

    // Edited and renamed, it stays one bot.
    mr5(&mut app, Mr5Event::BotEdit(Some("Form r5".into())));
    assert_eq!(said(&app, mr5_plugins::BOT_COMMAND), "node index.js");
    assert_eq!(said(&app, mr5_plugins::BOT_RESTART), "on");
    type_in(&mut app, mr5_plugins::BOT_NAME, "Renamed r5");
    mr5(&mut app, Mr5Event::BotSave);
    let bots = mr5_bots::specs(&said(&app, mr5_plugins::BOTS));
    assert_eq!(
        bots.iter().map(|bot| bot.name.as_str()).collect::<Vec<_>>(),
        ["Renamed r5"]
    );
    mr5(&mut app, Mr5Event::BotRemove("Renamed r5".into()));
    assert_eq!(
        mr5_bots::specs(stored(&folder)["mr5_text"]["bots"].as_str().unwrap_or("")),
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
    set(&mut app, Setting::On(Mr5::BotManager, true));
    type_in(&mut app, mr5_plugins::BOT_NAME, "Runner r5");
    type_in(
        &mut app,
        mr5_plugins::BOT_COMMAND,
        "echo \"ready as $BOT_TAG\"; sleep 30",
    );
    type_in(&mut app, mr5_plugins::BOT_ENV, "BOT_TAG=r5-bot");
    mr5(&mut app, Mr5Event::BotSave);
    mr5(&mut app, Mr5Event::BotStart("Runner r5".into()));
    assert!(mr5_bots::manager().running("Runner r5"));
    assert!(
        !mr5::subscriptions(&app).is_empty(),
        "the watch runs while a bot does"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while mr5_bots::manager()
        .lines("Runner r5", 10)
        .iter()
        .all(|line| !line.contains("ready as r5-bot"))
    {
        assert!(std::time::Instant::now() < deadline, "the bot printed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr5(
        Mr5::BotManager,
    )))));
    assert!(shows(&app, "ready as r5-bot"), "its output shows");
    assert!(shows(&app, "OUTPUT OF Runner r5"));
    set(&mut app, Setting::On(Mr5::BotManager, false));
    assert!(!mr5_bots::manager().running("Runner r5"), "off, it stops");
    mr5_bots::manager().forget("Runner r5");
}

/// Without a linked account Developer Portal says so and asks nothing.
#[test]
fn developer_portal_needs_a_linked_account() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    set(&mut app, Setting::On(Mr5::DevPortal, true));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr5(
        Mr5::DevPortal,
    )))));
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
    set(&mut app, Setting::On(Mr5::DevPortal, true));
    mr5(&mut app, Mr5Event::DevRefresh);
    assert_eq!(app.client.state().mr5_dev.get(mr5::APPS), Some(&None));
    came(
        &mut app,
        mr5::APPS,
        Ok(json!([
            {"id": "501", "name": "Music Bot r5", "description": "plays",
             "bot": {"id": "501", "username": "musicbot"}},
            {"id": "502", "name": "Team App r5", "team": {"id": "700", "name": "Crew"}},
        ])),
    );
    came(
        &mut app,
        mr5::TEAMS,
        Ok(json!([{"id": "700", "name": "Crew", "owner_user_id": "99"}])),
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr5(
        Mr5::DevPortal,
    )))));
    assert!(shows(&app, "Music Bot r5"));
    assert!(shows(&app, "Team Crew"));

    mr5(&mut app, Mr5Event::DevApp(Some("501".into())));
    assert_eq!(said(&app, mr5_plugins::APP_NAME), "Music Bot r5");
    assert_eq!(said(&app, mr5_plugins::BOT_USERNAME), "musicbot");
    assert!(shows(&app, "Application ID 501"));
    assert!(shows(&app, "Bot musicbot"));

    // Reset Token asks for a second click, then Discord.
    mr5(&mut app, Mr5Event::DevResetToken("501".into()));
    assert!(!mr5::waiting());
    assert!(shows(&app, "Click again to reset"));
    mr5(&mut app, Mr5Event::DevResetToken("501".into()));
    assert!(mr5::waiting());
    assert_eq!(app.client.state().mr5_dev.get(mr5::ACT), Some(&None));
    // Another change waits its turn: it'd be told the token's answer.
    mr5(&mut app, Mr5Event::DevSaveApp("501".into()));
    came(
        &mut app,
        mr5::ACT,
        Ok(json!({"token": "MTIzNDU2.abcdef.secret-part"})),
    );
    mr5(&mut app, Mr5Event::Tick);
    assert!(!mr5::waiting());
    assert_eq!(
        mr5::token_for("501").as_deref(),
        Some("MTIzNDU2.abcdef.secret-part")
    );
    assert!(
        !app.client.state().mr5_dev.contains_key(mr5::ACT),
        "the token leaves the core's state"
    );
    assert!(shows(&app, "Here is the bot's new token."));
    assert!(!shows(&app, "secret-part"), "only its start shows");
    // Handed to Bot Manager's form, not kept until a bot is saved.
    mr5(&mut app, Mr5Event::DevTokenToBot);
    assert_eq!(
        said(&app, mr5_plugins::BOT_ENV),
        "DISCORD_TOKEN=MTIzNDU2.abcdef.secret-part"
    );
    let kept = stored(&folder).to_string();
    assert!(!kept.contains("secret-part"), "nothing kept the token");
    mr5(&mut app, Mr5Event::DevForgetToken);
    assert_eq!(mr5::token_for("501"), None);
    // A bot picked there takes it in place of its old one, and nothing is
    // kept until it's saved; picked again later, it has its own.
    set(&mut app, Setting::On(Mr5::BotManager, true));
    type_in(
        &mut app,
        mr5_plugins::BOTS,
        &mr5_bots::kept(&[mr5_bots::Spec {
            name: "Handed r5".into(),
            command: "node index.js".into(),
            env: "DISCORD_TOKEN=old; LEVEL=1".into(),
            ..Default::default()
        }]),
    );
    mr5(&mut app, Mr5Event::BotEdit(Some("Handed r5".into())));
    assert_eq!(
        said(&app, mr5_plugins::BOT_ENV),
        "LEVEL=1; DISCORD_TOKEN=MTIzNDU2.abcdef.secret-part"
    );
    let kept = stored(&folder).to_string();
    assert!(!kept.contains("secret-part"), "nothing kept the token");
    mr5(&mut app, Mr5Event::BotEdit(None));
    mr5(&mut app, Mr5Event::BotEdit(Some("Handed r5".into())));
    assert_eq!(
        said(&app, mr5_plugins::BOT_ENV),
        "DISCORD_TOKEN=old; LEVEL=1"
    );
    mr5(&mut app, Mr5Event::BotEdit(None));

    // A refusal says why.
    type_in(&mut app, mr5_plugins::APP_NAME, "Renamed r5");
    mr5(&mut app, Mr5Event::DevSaveApp("501".into()));
    came(&mut app, mr5::ACT, Err("Missing Access".into()));
    mr5(&mut app, Mr5Event::Tick);
    assert_eq!(
        said(&app, mr5::DEV_SAID),
        "Discord refused it: Missing Access"
    );

    // A team opened asks for its members, who show with their roles; the
    // lists asked again after the refusal have come back.
    came(
        &mut app,
        mr5::TEAMS,
        Ok(json!([{"id": "700", "name": "Crew", "owner_user_id": "99"}])),
    );
    mr5(&mut app, Mr5Event::DevTeam(Some("700".into())));
    assert_eq!(said(&app, mr5_plugins::TEAM_NAME), "Crew");
    let members = mr5::members_key("700");
    assert_eq!(app.client.state().mr5_dev.get(&members), Some(&None));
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
    type_in(&mut app, mr5_plugins::TEAM_NEW, "Builders");
    mr5(&mut app, Mr5Event::DevCreateTeam);
    came(
        &mut app,
        mr5::ACT,
        Ok(json!({"id": "701", "name": "Builders"})),
    );
    mr5(&mut app, Mr5Event::Tick);
    assert_eq!(said(&app, mr5_plugins::DEV_TEAM), "701");
    assert_eq!(said(&app, mr5::DEV_SAID), "Team created.");
    assert_eq!(
        app.client.state().mr5_dev.get(mr5::APPS),
        Some(&None),
        "the lists are asked again"
    );
}

#[test]
fn an_invite_takes_a_name_or_an_old_tag_and_a_known_role() {
    assert_eq!(
        mr5::invite_body("@wumpus", "admin"),
        Some(json!({"username": "wumpus", "discriminator": null, "role": "admin"}))
    );
    assert_eq!(
        mr5::invite_body("old#0420", "read_only"),
        Some(json!({"username": "old", "discriminator": "0420", "role": "read_only"}))
    );
    assert_eq!(mr5::invite_body("x", "owner"), None);
    assert_eq!(mr5::invite_body("  ", "admin"), None);
}

#[test]
fn crashes_are_told_in_words() {
    let notice = mr5_bots::Notice::Crashed {
        name: "Music".into(),
        code: Some(1),
        again_in: Some(std::time::Duration::from_secs(4)),
    };
    assert_eq!(
        mr5::notice_words(&notice),
        "Bot Music crashed (1); it starts again in 4 s."
    );
    assert_eq!(
        mr5::notice_words(&mr5_bots::Notice::GaveUp {
            name: "Music".into()
        }),
        "Bot Music crashed too often and isn't started again."
    );
}
