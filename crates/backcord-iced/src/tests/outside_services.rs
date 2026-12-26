//! The integrations of `settings/pages/outside_services_page.rs` and `outside_services.rs`.

use super::{preview, shows};
use crate::{
    app::{App, Message},
    outside_services::{Event as OutsideServicesEvent, Found},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        outside_services_page::{self, OutsideServices, Setting},
    },
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn dialog(app: &mut App, plugin: OutsideServices) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::OutsideServices(plugin),
    ))));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::OutsideServices(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_integrations_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in OutsideServices::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!outside_services_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::OutsideServices(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(outside_services_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq4_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        outside_services_page::is_on(&kept.prefs, OutsideServices::AnimeSearch),
        "after a restart"
    );
}

/// Anime and Manga Search's dialog shows what a search found, with its
/// source kept and what's typed or found not.
#[test]
fn anime_search_shows_the_titles_found() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(OutsideServices::AnimeSearch, true));
    set(
        &mut app,
        Setting::Text(outside_services_page::ANIME_QUERY, "frieren".into()),
    );
    set(
        &mut app,
        Setting::Text(outside_services_page::ANIME_SOURCE, "mal".into()),
    );
    dialog(&mut app, OutsideServices::AnimeSearch);
    assert!(shows(&app, "Search Anime"));
    assert!(shows(&app, "Search Manga and Novels"));
    let found = Found {
        title: "Sousou no Frieren".into(),
        facts: "TV · 28 episodes".into(),
        synopsis: "After the party of heroes.".into(),
        link: "https://kitsu.app/anime/sousou-no-frieren".into(),
    };
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::AnimeCame(
        Ok(vec![found]),
    )));
    for words in [
        "Sousou no Frieren",
        "TV · 28 episodes",
        "After the party of heroes.",
        "Copy Link",
        "Open Its Page",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::AnimeCame(
        Ok(Vec::new()),
    )));
    assert!(shows(&app, "Nothing found."));
    assert!(!shows(&app, "Sousou no Frieren"));
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::AnimeCame(
        Err("The site answered 429.".into()),
    )));
    assert!(shows(&app, "The site answered 429."));
    assert_eq!(
        stored(&folder)["mq4_text"],
        serde_json::json!({"anime_source": "mal"})
    );
}

/// Aurora RGB Lighting sends nothing while off or in the preview, and its
/// port is the one written, or AuroraGSI's.
#[test]
fn aurora_keeps_its_port_and_stays_quiet_in_the_preview() {
    let (mut app, folder) = preview();
    assert_eq!(
        crate::outside_services::aurora_port(&app.layout.prefs),
        9088
    );
    set(&mut app, Setting::On(OutsideServices::Aurora, true));
    set(
        &mut app,
        Setting::Text(outside_services_page::AURORA_PORT, "9100".into()),
    );
    assert_eq!(
        crate::outside_services::aurora_port(&app.layout.prefs),
        9100
    );
    assert_eq!(stored(&folder)["mq4_text"]["aurora_port"], "9100");
    let _ = app.shell_sync();
    dialog(&mut app, OutsideServices::Aurora);
    assert!(shows(&app, "AURORA"));
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::AuroraSent(
        Err("Aurora isn't answering on this port.".into()),
    )));
    assert!(shows(&app, "Aurora isn't answering on this port."));
    set(
        &mut app,
        Setting::Text(outside_services_page::AURORA_PORT, "zero".into()),
    );
    assert_eq!(
        crate::outside_services::aurora_port(&app.layout.prefs),
        9088
    );
}

/// DM by User ID's dialog takes an id; what isn't one is said so, and
/// the bot's DMs list only while it's on.
#[test]
fn dm_by_user_id_asks_for_a_real_id() {
    use backcord_core::backcord_discord::botlogin;
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(OutsideServices::DmById, true));
    dialog(&mut app, OutsideServices::DmById);
    assert!(shows(&app, "Open DM"));
    set(
        &mut app,
        Setting::Text(outside_services_page::DM_ID, "12".into()),
    );
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::OpenDm));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("A user ID is 17 to 20 digits.")
    );
    set(
        &mut app,
        Setting::Text(outside_services_page::DM_ID, "80351110224678912".into()),
    );
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::OpenDm));
    assert_eq!(
        outside_services_page::text_of(&app.layout.prefs, outside_services_page::DM_ID),
        "",
        "taken"
    );
    // Not a bot here, so nothing lists by itself whatever the switch.
    assert!(!botlogin::lists_dms());
}

/// Image Text (OCR): a picture's menu has Copy Text in Image only while
/// it's on, not for a video; what's read is copied and said, and its
/// dialog keeps the last text for the moment.
#[test]
fn image_text_reads_from_a_pictures_menu() {
    let (mut app, folder) = preview();
    super::a_picture_shown(&mut app);
    let rows = |app: &App, video| {
        let mut rows = Vec::new();
        crate::outside_services::ocr_row(&app.layout.prefs, &mut rows, 0, video);
        rows.len()
    };
    assert_eq!(rows(&app, false), 0, "off");
    let _ = crate::outside_services::ocr_start(&mut app, "i0", 0);
    assert_eq!(app.client.state().notice, None, "off");
    set(&mut app, Setting::On(OutsideServices::Ocr, true));
    assert_eq!(rows(&app, false), 1);
    assert_eq!(rows(&app, true), 0, "not for a video");
    let _ = crate::outside_services::ocr_start(&mut app, "i0", 0);
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Reading the image's text…")
    );
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::OcrCame(Ok(
        "Hello\nworld".into(),
    ))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Text copied: Hello world")
    );
    dialog(&mut app, OutsideServices::Ocr);
    assert!(shows(&app, "LAST TEXT READ"));
    assert!(shows(&app, "LANGUAGE"));
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::OcrCame(Ok(
        String::new(),
    ))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("No text was found in the image.")
    );
    set(
        &mut app,
        Setting::Text(outside_services_page::OCR_LANGUAGE, "it-IT".into()),
    );
    assert_eq!(
        stored(&folder)["mq4_text"],
        serde_json::json!({"ocr_language": "it-IT"})
    );
}

/// Music Previews: a message with a music link gets Play Preview only
/// while it's on; pressed, it loads, and what comes for a link no longer
/// asked for is dropped. A failure is said.
#[test]
fn music_previews_offer_a_button_under_a_music_link() {
    use crate::outside_services::{PREVIEW_LOADING, PREVIEW_PLAYING};
    let (mut app, _folder) = preview();
    let link = "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT";
    super::change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(
            backcord_core::chat::ChatMessage {
                item: "i0".into(),
                author: "Sam".into(),
                body: format!("listen {link}"),
                ..Default::default()
            },
        )]);
    });
    assert!(!shows(&app, "Play Preview"), "off");
    set(&mut app, Setting::On(OutsideServices::MusicPreview, true));
    assert!(shows(&app, "Play Preview"));
    let said = |app: &App, key| outside_services_page::text_of(&app.layout.prefs, key).to_owned();
    let _ = app.update(Message::OutsideServices(
        OutsideServicesEvent::PreviewToggle(link.into()),
    ));
    assert_eq!(said(&app, PREVIEW_LOADING), link);
    assert!(shows(&app, "Loading preview…"));
    // Pressed again while loading, it's given up, and what comes is dropped.
    let _ = app.update(Message::OutsideServices(
        OutsideServicesEvent::PreviewToggle(link.into()),
    ));
    assert_eq!(said(&app, PREVIEW_LOADING), "");
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::PreviewCame(
        link.into(),
        Ok(b"not a sound".to_vec().into()),
    )));
    assert_eq!(said(&app, PREVIEW_PLAYING), "");
    let _ = app.update(Message::OutsideServices(
        OutsideServicesEvent::PreviewToggle(link.into()),
    ));
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::PreviewCame(
        link.into(),
        Err("This song has no preview.".into()),
    )));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("This song has no preview.")
    );
    assert!(shows(&app, "Play Preview"));
    // What plays shows Stop Preview until the clock sees it ended.
    app.layout
        .prefs
        .mq4_text
        .insert(PREVIEW_PLAYING.into(), link.into());
    assert!(shows(&app, "Stop Preview"));
    let _ = app.update(Message::OutsideServices(OutsideServicesEvent::PreviewTick));
    assert!(shows(&app, "Play Preview"));
    // Turned off, what plays stops.
    app.layout
        .prefs
        .mq4_text
        .insert(PREVIEW_PLAYING.into(), link.into());
    set(&mut app, Setting::On(OutsideServices::MusicPreview, false));
    let _ = app.sync();
    assert_eq!(said(&app, PREVIEW_PLAYING), "");
}

/// MCP Server: turned on, it has a token of its own, kept; its tools read
/// the preview's servers and the conversation open, and send_message
/// writes there. Off, a request gets no answer.
#[test]
fn the_mcp_server_answers_tools_over_what_the_window_has() {
    use serde_json::json;
    let (mut app, folder) = preview();
    assert_eq!(crate::outside_services::mcp_port(&app.layout.prefs), 7272);
    set(&mut app, Setting::On(OutsideServices::Mcp, true));
    let token = outside_services_page::text_of(&app.layout.prefs, outside_services_page::MCP_TOKEN)
        .to_owned();
    assert_eq!(token.len(), 32);
    assert_eq!(stored(&folder)["mq4_text"]["mcp_token"], token.as_str());
    dialog(&mut app, OutsideServices::Mcp);
    assert!(shows(&app, "Copy Token"));
    assert!(shows(&app, "Copy Address"));
    let call = |app: &App, name: &str, arguments: serde_json::Value| {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        let (answer, acts) = crate::mcp_server::answer(app.client.state(), &request);
        let result = answer.expect("an answer")["result"].clone();
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        (result["isError"] == true, text, acts)
    };
    let (failed, servers, _) = call(&app, "list_servers", json!({}));
    assert!(!failed);
    let servers: serde_json::Value = serde_json::from_str(&servers).expect("json");
    assert!(
        servers
            .as_array()
            .is_some_and(|servers| !servers.is_empty())
    );
    let (failed, open, _) = call(&app, "current_channel", json!({}));
    assert!(!failed, "{open}");
    let (failed, read, _) = call(&app, "read_messages", json!({"limit": 3}));
    assert!(!failed, "{read}");
    let read: serde_json::Value = serde_json::from_str(&read).expect("json");
    assert!(
        read["messages"]
            .as_array()
            .is_some_and(|read| read.len() <= 3)
    );
    let (failed, _, acts) = call(&app, "open_channel", json!({"channel_id": "nowhere"}));
    assert!(failed && acts.is_empty());
    let (failed, _, acts) = call(
        &app,
        "send_message",
        json!({"content": "hi from the agent"}),
    );
    assert_eq!(failed, app.client.state().selected.is_none());
    assert_eq!(acts.len(), usize::from(!failed));
    // A conversation not open, in the preview, which sends from the one on
    // screen alone: the agent is told it didn't go.
    let state = app.client.state();
    let elsewhere = state
        .rooms
        .iter()
        .find(|room| state.selected.as_ref() != Some(&room.id) && !room.voice)
        .map(|room| room.id.clone())
        .expect("another conversation");
    let (failed, why, acts) = call(
        &app,
        "send_message",
        json!({"content": "hi", "channel_id": elsewhere}),
    );
    assert!(failed && acts.is_empty(), "{why}");
    let (failed, _, _) = call(&app, "delete_everything", json!({}));
    assert!(failed);
}
