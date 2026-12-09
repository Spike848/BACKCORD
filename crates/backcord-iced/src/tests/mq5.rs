//! The plug-ins of settings/pages/mq5_plugins.rs and mq5.rs.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    mq5::Event as Mq5Event,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq5_plugins::{self, Mq5, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mq5(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_mq5_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq5::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mq5_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mq5(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq5_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq5_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq5_plugins::is_on(&kept.prefs, Mq5::RegexTester),
        "after a restart"
    );
}

/// A regex block is marked as one, and its tester is there only while
/// Regex Tester is on; what a try found is kept for the text it was for.
#[test]
fn regex_tester_goes_under_regex_blocks_while_on() {
    let (mut app, _folder) = preview();
    let fence = "\u{60}".repeat(3);
    let body = crate::markdown::parse(
        &format!("{fence}regex\n(\\d+)\n{fence}\n{fence}rust\nlet x;\n{fence}"),
        &[],
        0,
        "d:1",
        |_| true,
    );
    let marked: Vec<bool> = body.parts.iter().map(|part| part.regex).collect();
    assert_eq!(marked, [true, false]);
    let block = body.parts[0].plain();
    crate::mq5::sync(&mut app);
    assert!(crate::mq5_regex::under(app.ctx().look.theme, block.clone()).is_none(), "off");
    set(&mut app, Setting::On(Mq5::RegexTester, true));
    crate::mq5::sync(&mut app);
    assert!(crate::mq5_regex::under(app.ctx().look.theme, block.clone()).is_some());
    let _ = app.update(Message::Mq5(Mq5Event::RegexTyped(
        block.clone(),
        "a 12 b 7".into(),
    )));
    let tested = backcord_core::mq5_regex::test(&block, "a 12 b 7");
    assert_eq!(crate::mq5_regex::shown(&block), Some(String::new()));
    // An answer for a text since replaced is dropped.
    let _ = app.update(Message::Mq5(Mq5Event::RegexTested(
        block.clone(),
        "a 1".into(),
        tested.clone(),
    )));
    assert_eq!(crate::mq5_regex::shown(&block), Some(String::new()));
    let _ = app.update(Message::Mq5(Mq5Event::RegexTested(
        block.clone(),
        "a 12 b 7".into(),
        tested,
    )));
    assert_eq!(
        crate::mq5_regex::shown(&block).as_deref(),
        Some("2 matches\n2: “12”  #1=“12”\n7: “7”  #1=“7”")
    );
    set(&mut app, Setting::On(Mq5::RegexTester, false));
    crate::mq5::sync(&mut app);
    assert_eq!(crate::mq5_regex::shown(&block), None);
}

fn dialog(app: &mut App, plugin: Mq5) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq5(plugin)))));
}

/// Bot Stats' panel reads the account, the gateway and the servers when
/// asked, only while it's on.
#[test]
fn bot_stats_reads_its_numbers_into_its_dialog() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Mq5(Mq5Event::BotTick));
    assert!(mq5_plugins::text_of(&app.layout.prefs, crate::mq5_bot::STATS).is_empty());
    set(&mut app, Setting::On(Mq5::BotStats, true));
    dialog(&mut app, Mq5::BotStats);
    assert!(shows(&app, "Not read yet."));
    interact(&mut app, |ui| {
        ui.click("Refresh").expect("the button");
    });
    let stats = mq5_plugins::text_of(&app.layout.prefs, crate::mq5_bot::STATS).to_owned();
    assert!(stats.contains("Servers: "), "{stats}");
    assert!(stats.contains("Ping: "), "{stats}");
    assert!(shows(&app, "GATEWAY LOG"));
    assert!(stored(&folder)["mq5_text"].is_null(), "nothing of it is kept");
}

/// Bot API Explorer keeps the method, path and body, never the token; a
/// ready call fills them, and the answer shows with its status.
#[test]
fn bot_api_explorer_keeps_the_request_and_never_the_token() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(Mq5::ApiExplorer, true));
    set(
        &mut app,
        Setting::Text(crate::mq5_bot::API_TOKEN, "secret.token".into()),
    );
    dialog(&mut app, Mq5::ApiExplorer);
    interact(&mut app, |ui| {
        ui.click("DELETE").expect("the method");
    });
    assert_eq!(stored(&folder)["mq5_text"]["api_method"], "DELETE");
    interact(&mut app, |ui| {
        ui.click("Its servers").expect("the ready call");
    });
    let kept = stored(&folder);
    assert_eq!(
        kept["mq5_text"],
        serde_json::json!({"api_method": "GET", "api_path": "/users/@me/guilds"})
    );
    assert!(!kept.to_string().contains("secret.token"));
    let _ = app.update(Message::Mq5(Mq5Event::ApiCame(Ok(
        backcord_core::backcord_discord::mq5_bot_api::Answer {
            status: 200,
            reason: "OK".into(),
            ms: 5,
            body: "{\n  \"id\": \"1\"\n}".into(),
        },
    ))));
    assert!(shows(&app, "200 OK · 5 ms"));
    assert!(shows(&app, "Copy Answer"));
    let _ = app.update(Message::Mq5(Mq5Event::ApiCame(Err(
        "Write the bot's token first.".into(),
    ))));
    assert!(shows(&app, "Write the bot's token first."));
}
