//! The plug-ins of settings/pages/inspect_tools_page.rs and inspect_tools.rs.

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    inspect_tools::Event as InspectToolsEvent,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        inspect_tools_page::{self, InspectTools, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::InspectTools(setting)));
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_inspect_tools_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in InspectTools::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!inspect_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::InspectTools(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(inspect_tools_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq5_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        inspect_tools_page::is_on(&kept.prefs, InspectTools::Archive),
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
    crate::inspect_tools::sync(&mut app);
    assert!(
        crate::regex_tester::under(app.ctx().look.theme, block.clone()).is_none(),
        "off"
    );
    set(&mut app, Setting::On(InspectTools::RegexTester, true));
    crate::inspect_tools::sync(&mut app);
    assert!(crate::regex_tester::under(app.ctx().look.theme, block.clone()).is_some());
    let _ = app.update(Message::InspectTools(InspectToolsEvent::RegexTyped(
        block.clone(),
        "a 12 b 7".into(),
    )));
    let tested = backcord_core::regex_tester::test(&block, "a 12 b 7");
    assert_eq!(crate::regex_tester::shown(&block), Some(String::new()));
    // An answer for a text since replaced is dropped.
    let _ = app.update(Message::InspectTools(InspectToolsEvent::RegexTested(
        block.clone(),
        "a 1".into(),
        tested.clone(),
    )));
    assert_eq!(crate::regex_tester::shown(&block), Some(String::new()));
    let _ = app.update(Message::InspectTools(InspectToolsEvent::RegexTested(
        block.clone(),
        "a 12 b 7".into(),
        tested,
    )));
    assert_eq!(
        crate::regex_tester::shown(&block).as_deref(),
        Some("2 matches\n2: “12”  #1=“12”\n7: “7”  #1=“7”")
    );
    set(&mut app, Setting::On(InspectTools::RegexTester, false));
    crate::inspect_tools::sync(&mut app);
    assert_eq!(crate::regex_tester::shown(&block), None);
}

fn dialog(app: &mut App, plugin: InspectTools) {
    open(app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::InspectTools(
        plugin,
    )))));
}

/// Bot Stats' panel reads the account, the gateway and the servers when
/// asked, only while it's on.
#[test]
fn bot_stats_reads_its_numbers_into_its_dialog() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::InspectTools(InspectToolsEvent::BotTick));
    assert!(inspect_tools_page::text_of(&app.layout.prefs, crate::bot_tools::STATS).is_empty());
    set(&mut app, Setting::On(InspectTools::BotStats, true));
    dialog(&mut app, InspectTools::BotStats);
    assert!(shows(&app, "Not read yet."));
    interact(&mut app, |ui| {
        ui.click("Refresh").expect("the button");
    });
    let stats = inspect_tools_page::text_of(&app.layout.prefs, crate::bot_tools::STATS).to_owned();
    assert!(stats.contains("Servers: "), "{stats}");
    assert!(stats.contains("Ping: "), "{stats}");
    assert!(shows(&app, "GATEWAY LOG"));
    assert!(
        stored(&folder)["mq5_text"].is_null(),
        "nothing of it is kept"
    );
}

/// Bot API Explorer keeps the method, path and body, never the token; a
/// ready call fills them, and the answer shows with its status.
#[test]
fn bot_api_explorer_keeps_the_request_and_never_the_token() {
    let (mut app, folder) = preview();
    set(&mut app, Setting::On(InspectTools::ApiExplorer, true));
    set(
        &mut app,
        Setting::Text(crate::bot_tools::API_TOKEN, "secret.token".into()),
    );
    dialog(&mut app, InspectTools::ApiExplorer);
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
    let _ = app.update(Message::InspectTools(InspectToolsEvent::ApiCame(Ok(
        backcord_core::backcord_discord::bot_api::Answer {
            status: 200,
            reason: "OK".into(),
            ms: 5,
            body: "{\n  \"id\": \"1\"\n}".into(),
        },
    ))));
    assert!(shows(&app, "200 OK · 5 ms"));
    assert!(shows(&app, "Copy Answer"));
    let _ = app.update(Message::InspectTools(InspectToolsEvent::ApiCame(Err(
        "Write the bot's token first.".into(),
    ))));
    assert!(shows(&app, "Write the bot's token first."));
}

/// A picture of one colour.
fn flat(width: u32, height: u32, colour: [u8; 4]) -> std::sync::Arc<backcord_core::chat::Picture> {
    use backcord_core::chat::{Picture, Pixels};
    let pixels = colour.repeat((width * height) as usize);
    std::sync::Arc::new(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, pixels),
        ..Default::default()
    })
}

/// Image Compare's rows are in a picture's menu only while it's on; the
/// first picture is picked, another opens the dialog, and closing keeps
/// the first.
#[test]
fn image_compare_picks_two_pictures_from_their_menus() {
    use crate::menus::MenuAct;
    let (mut app, _folder) = preview();
    super::a_picture_shown(&mut app);
    let acts = |app: &App| {
        let mut rows = Vec::new();
        crate::image_compare::rows(app, &mut rows, "i0", 0, false);
        rows.into_iter().map(|row| row.act).collect::<Vec<_>>()
    };
    assert!(acts(&app).is_empty(), "off");
    set(&mut app, Setting::On(InspectTools::ImageCompare, true));
    assert_eq!(acts(&app), [MenuAct::ImageComparePick]);
    let _ = crate::image_viewer::media_act(&mut app, MenuAct::ImageComparePick, "i0".into(), 0);
    let first = app.inspect_tools.compare.first.clone().expect("picked");
    assert_eq!((first.name.as_str(), first.picture.width), ("a.png", 800));
    assert_eq!(acts(&app), [MenuAct::ImageComparePick], "not with itself");
    // Another picture is picked first: this one compares with it.
    app.inspect_tools.compare.first = Some(crate::image_compare::Shot {
        item: "other".into(),
        index: 0,
        name: "b.png".into(),
        picture: flat(8, 4, [0, 255, 0, 255]),
    });
    assert_eq!(
        acts(&app),
        [MenuAct::ImageCompareWith, MenuAct::ImageComparePick]
    );
    let _ = crate::image_viewer::media_act(&mut app, MenuAct::ImageCompareWith, "i0".into(), 0);
    assert!(crate::image_compare::open(&app.inspect_tools.compare));
    assert!(shows(&app, "Image Compare"));
    assert!(shows(&app, "b.png"));
    interact(&mut app, |ui| {
        ui.click("Swap").expect("the button");
    });
    assert_eq!(
        app.inspect_tools
            .compare
            .first
            .as_ref()
            .map(|shot| shot.name.as_str()),
        Some("a.png")
    );
    // A file that came for a picture no longer picked is dropped.
    let _ = app.update(Message::InspectTools(InspectToolsEvent::CompareCame(
        "gone".into(),
        0,
        Ok(flat(2, 2, [9, 9, 9, 255])),
    )));
    assert_eq!(
        app.inspect_tools
            .compare
            .first
            .as_ref()
            .map(|shot| shot.picture.width),
        Some(800)
    );
    interact(&mut app, |ui| {
        ui.click("Close").expect("the button");
    });
    assert!(!crate::image_compare::open(&app.inspect_tools.compare));
    assert!(
        app.inspect_tools.compare.first.is_some(),
        "the first stays picked"
    );
    set(&mut app, Setting::On(InspectTools::ImageCompare, false));
    crate::inspect_tools::sync(&mut app);
    assert!(
        app.inspect_tools.compare.first.is_none(),
        "turned off, it goes"
    );
}

/// A picture's own file that comes after Swap moved it to the other side
/// still takes the place of the chat's.
#[test]
fn image_compare_file_finds_its_picture_after_swap() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(InspectTools::ImageCompare, true));
    let shot = |item: &str| crate::image_compare::Shot {
        item: item.into(),
        index: 0,
        name: item.into(),
        picture: flat(8, 4, [0, 255, 0, 255]),
    };
    app.inspect_tools.compare = crate::image_compare::Compare {
        first: Some(shot("one")),
        second: Some(shot("two")),
        split: 500,
    };
    let _ = app.update(Message::InspectTools(InspectToolsEvent::CompareSwap));
    for item in ["one", "two"] {
        let _ = app.update(Message::InspectTools(InspectToolsEvent::CompareCame(
            item.into(),
            0,
            Ok(flat(30, 20, [9, 9, 9, 255])),
        )));
    }
    let compare = &app.inspect_tools.compare;
    for side in [&compare.first, &compare.second] {
        assert_eq!(side.as_ref().map(|shot| shot.picture.width), Some(30));
    }
}

/// The dialog draws the first picture left of the slider and the second
/// right of it, each cut at the split.
#[test]
fn image_compare_draws_each_picture_on_its_side() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(InspectTools::ImageCompare, true));
    let shot = |name: &str, colour| crate::image_compare::Shot {
        item: name.into(),
        index: 0,
        name: name.into(),
        picture: flat(200, 100, colour),
    };
    app.inspect_tools.compare = crate::image_compare::Compare {
        first: Some(shot("green", [0, 255, 0, 255])),
        second: Some(shot("magenta", [255, 0, 255, 255])),
        split: 500,
    };
    // Where each colour is drawn, across: its first and last column.
    let spans = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (wide, _, rgba) = super::drawn_open(&mut ui);
        let mut spans = [None::<(u32, u32)>; 2];
        for (at, pixel) in rgba.chunks_exact(4).enumerate() {
            let which = match pixel {
                [r, g, b, _] if *g > 200 && *r < 60 && *b < 60 => 0,
                [r, g, b, _] if *g < 60 && *r > 200 && *b > 200 => 1,
                _ => continue,
            };
            let x = at as u32 % wide;
            let span = spans[which].get_or_insert((x, x));
            *span = (span.0.min(x), span.1.max(x));
        }
        spans
    };
    let [green, magenta] = spans(&app);
    let (green, magenta) = (green.expect("the first"), magenta.expect("the second"));
    assert!(green.1 < magenta.0, "{green:?} left of {magenta:?}");
    let _ = app.update(Message::InspectTools(InspectToolsEvent::CompareSplit(
        crate::image_compare::WHOLE,
    )));
    let [green_all, magenta_none] = spans(&app);
    assert!(magenta_none.is_none(), "the first covers it all");
    let green_all = green_all.expect("the first");
    assert!(
        (green_all.1 - green_all.0) * 2 > (green.1 - green.0) * 3,
        "{green_all:?} is wider than {green:?}"
    );
}

/// The account's own Spotify activity: a song from 0 to 100 s.
fn spotify(title: &str) -> backcord_core::chat::Activity {
    backcord_core::chat::Activity {
        kind: backcord_core::chat::ActivityKind::Listening,
        name: "Spotify".into(),
        details: Some(title.into()),
        state: Some("An Artist".into()),
        party: None,
        party_id: None,
        application_id: None,
        start: Some(0),
        end: Some(100_000),
        large_image: None,
        large_text: None,
        small_image: None,
        small_text: None,
        url: None,
        link: None,
        emoji: None,
        buttons: Box::new([]),
        session_id: None,
        joinable: false,
    }
}

/// Spotify Lyrics Status follows the account's Spotify song: each line
/// becomes the status once, at its time, and the status there was comes
/// back when the song ends or the plug-in goes off.
#[test]
fn spotify_lyrics_status_follows_the_song_line_by_line() {
    use backcord_core::chat::CustomStatus;
    let (mut app, _folder) = preview();
    let before = CustomStatus {
        text: "mine".into(),
        ..Default::default()
    };
    let mine = before.clone();
    super::change(&mut app, |state| {
        state.discord_online = true;
        state.custom_status = Some(mine);
        state.discord_activities = vec![spotify("A Song")].into();
    });
    let tick = |app: &mut App, at: u64| {
        let _ = crate::lyrics_status::tick(app, at);
    };
    // The window wakes for a line's beginning, not each second between.
    let rests = |app: &App, at: u64| crate::lyrics_status::rests_until(app, at);
    tick(&mut app, 1000);
    assert_eq!(app.inspect_tools.lyrics.song, None, "off");
    set(&mut app, Setting::On(InspectTools::LyricStatus, true));
    assert_eq!(rests(&app, 1000), 0, "a new song");
    tick(&mut app, 1000);
    assert_eq!(rests(&app, 1000), 100_000, "its end, or its words come");
    assert_eq!(
        app.inspect_tools.lyrics.song.as_deref(),
        Some("A Song\nAn Artist")
    );
    assert_eq!(
        app.inspect_tools.lyrics.shown, None,
        "its words haven't come yet"
    );
    let lines = backcord_core::lyrics_status::parse("[00:02.00] one\n[00:05.00] two\n[00:08.00]");
    let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
        "Another\nSong".into(),
        Ok(lines.clone()),
    )));
    assert!(
        app.inspect_tools.lyrics.lines.is_none(),
        "another song's are dropped"
    );
    let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
        "A Song\nAn Artist".into(),
        Ok(lines),
    )));
    assert_eq!(
        inspect_tools_page::text_of(&app.layout.prefs, crate::lyrics_status::SAID),
        "A Song — 3 lines"
    );
    assert_eq!(rests(&app, 1000), 0, "they came");
    tick(&mut app, 1000);
    assert_eq!(app.inspect_tools.lyrics.shown.as_deref(), Some("♪"));
    assert_eq!(app.inspect_tools.lyrics.before, Some(Some(before)));
    assert_eq!(rests(&app, 1000), 2000, "till the next line");
    assert_eq!(rests(&app, 2500), 0, "it began");
    tick(&mut app, 2500);
    assert_eq!(app.inspect_tools.lyrics.shown.as_deref(), Some("♪ one"));
    assert_eq!(rests(&app, 2500), 5000);
    set(
        &mut app,
        Setting::Text(crate::lyrics_status::MARK, "🎵".into()),
    );
    tick(&mut app, 6000);
    assert_eq!(app.inspect_tools.lyrics.shown.as_deref(), Some("🎵 two"));
    tick(&mut app, 9000);
    assert_eq!(app.inspect_tools.lyrics.shown.as_deref(), Some("🎵"));
    // The song over, nothing is followed and the status is given back.
    tick(&mut app, 100_000);
    assert_eq!(app.inspect_tools.lyrics.shown, None);
    assert_eq!(app.inspect_tools.lyrics.before, None);
    // A song without timed words leaves the status alone.
    tick(&mut app, 1000);
    let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
        "A Song\nAn Artist".into(),
        Err("This song has no timed lyrics on lrclib.net.".into()),
    )));
    tick(&mut app, 3000);
    assert_eq!(app.inspect_tools.lyrics.shown, None);
    assert!(
        app.inspect_tools.lyrics.song.is_some(),
        "not asked for again"
    );
    // Turned off while a line shows, it stops at the next change.
    let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
        "A Song\nAn Artist".into(),
        Ok(backcord_core::lyrics_status::parse("[00:01.00] la")),
    )));
    tick(&mut app, 3000);
    assert_eq!(app.inspect_tools.lyrics.shown.as_deref(), Some("🎵 la"));
    set(&mut app, Setting::On(InspectTools::LyricStatus, false));
    crate::inspect_tools::sync(&mut app);
    assert_eq!(app.inspect_tools.lyrics.shown, None);
    assert_eq!(app.inspect_tools.lyrics.song, None);
}

/// The status to give back waits while Discord is offline, and for an
/// account switched away from while a line showed until it's back.
#[test]
fn a_status_to_give_back_waits_for_its_account() {
    use backcord_core::chat::CustomStatus;
    let status = |text: &str| {
        Some(CustomStatus {
            text: text.into(),
            ..Default::default()
        })
    };
    let tick = |app: &mut App, at: u64| {
        let _ = crate::lyrics_status::tick(app, at);
    };
    let sing = |app: &mut App, user: &str, mine: &str| {
        super::change(app, |state| {
            state.discord_online = true;
            state.discord_user = Some(user.into());
            state.custom_status = status(mine);
            state.discord_activities = vec![spotify("A Song")].into();
        });
        tick(app, 1000);
        let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
            "A Song\nAn Artist".into(),
            Ok(backcord_core::lyrics_status::parse("[00:01.00] la")),
        )));
        tick(app, 3000);
    };
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(InspectTools::LyricStatus, true));
    sing(&mut app, "1", "one's");
    assert_eq!(app.inspect_tools.lyrics.before, Some(status("one's")));
    // The song ends offline: nothing could be given back yet.
    super::change(&mut app, |state| {
        state.discord_online = false;
        state.discord_activities = Vec::new().into();
    });
    tick(&mut app, 4000);
    assert_eq!(app.inspect_tools.lyrics.before, Some(status("one's")));
    // Another account is switched to, and sings too.
    sing(&mut app, "2", "two's");
    assert_eq!(app.inspect_tools.lyrics.before, Some(status("two's")));
    // Back and forth in one song: the line the first still has isn't what it's
    // to be given back.
    sing(&mut app, "1", "♪ la");
    assert_eq!(app.inspect_tools.lyrics.before, Some(status("one's")));
    sing(&mut app, "2", "two's");
    assert_eq!(app.inspect_tools.lyrics.before, Some(status("two's")));
    super::change(&mut app, |state| {
        state.discord_activities = Vec::new().into();
    });
    tick(&mut app, 4000);
    assert_eq!(app.inspect_tools.lyrics.before, None, "given back");
    let kept = |app: &App| app.layout.prefs.mq5_text.get("lyrics_before").cloned();
    let waiting = kept(&app).expect("the first one's waits");
    assert!(waiting.contains("one's") && !waiting.contains("two's"));
    // The first is back, its status still the line.
    super::change(&mut app, |state| {
        state.discord_user = Some("1".into());
        state.custom_status = status("♪ la");
    });
    tick(&mut app, 4000);
    assert_eq!(kept(&app), None, "given back");
}

/// System Media Controls' dialog says nothing plays when no player does,
/// with its buttons there; the players are followed only while it's on.
#[test]
fn system_media_controls_follow_the_player_only_while_on() {
    let (mut app, _folder) = preview();
    assert!(!crate::inspect_tools::media(&app.layout.prefs));
    set(&mut app, Setting::On(InspectTools::MediaControls, true));
    assert!(crate::inspect_tools::media(&app.layout.prefs));
    dialog(&mut app, InspectTools::MediaControls);
    assert!(shows(&app, "NOW PLAYING"));
    assert!(shows(&app, "Previous"));
    assert!(shows(&app, "Next"));
    assert_eq!(
        PluginGroup::of(&Pref::InspectTools(Setting::On(
            InspectTools::MediaControls,
            true
        ))),
        Some(PluginGroup::Activity)
    );
}

/// Server Archive takes the open channel as the archive, kept; Save to
/// Archive is in a message's menu only while it's on with a channel
/// chosen, and never in the archive itself.
#[test]
fn server_archive_takes_the_open_channel_and_offers_save_to_archive() {
    let (mut app, folder) = preview();
    super::a_picture_shown(&mut app);
    let open_room = app
        .client
        .state()
        .selected_room()
        .map(|room| room.id.clone())
        .expect("an open room");
    super::change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        if let Some(message) = messages.first_mut() {
            std::sync::Arc::make_mut(message).can_forward = true;
        }
        state.messages = std::sync::Arc::new(messages);
    });
    assert!(crate::server_archive::row(&app, "i0").is_none(), "off");
    set(&mut app, Setting::On(InspectTools::Archive, true));
    assert!(
        crate::server_archive::row(&app, "i0").is_none(),
        "none chosen"
    );
    set(
        &mut app,
        Setting::Text(crate::server_archive::ARCHIVE, "elsewhere".into()),
    );
    assert!(crate::server_archive::row(&app, "i0").is_some());
    // A channel that can't take it: said, and nothing is left half done.
    let _ = crate::server_archive::save(&mut app, "i0".into());
    assert!(app.client.state().forwarding.is_none());
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some(
            "The archive can't take this message: choose its channel again in Server Archive's settings."
        )
    );
    dialog(&mut app, InspectTools::Archive);
    assert!(shows(&app, "A channel this account can't see now."));
    interact(&mut app, |ui| {
        ui.click("Use the Open Channel").expect("the button");
    });
    assert_eq!(
        stored(&folder)["mq5_text"]["archive_room"],
        open_room.as_str()
    );
    assert!(
        crate::server_archive::row(&app, "i0").is_none(),
        "not in the archive itself"
    );
    interact(&mut app, |ui| {
        ui.click("Forget It").expect("the button");
    });
    assert_eq!(crate::server_archive::archive(&app.layout.prefs), None);
}

/// Forwarding opens the archive, which may be in another server: back to the
/// conversation it was, and a voice channel's chat without joining its call.
#[test]
fn save_to_archive_comes_back_to_where_it_was() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, _folder) = preview();
    let archive = app.client.state().selected.clone().expect("a channel");
    let dm = app.client.state().rooms.iter();
    let dm = dm
        .filter(|room| room.direct && !room.request)
        .map(|room| room.id.clone())
        .next()
        .expect("a DM");
    set(&mut app, Setting::On(InspectTools::Archive, true));
    set(
        &mut app,
        Setting::Text(crate::server_archive::ARCHIVE, archive),
    );
    app.client.dispatch(Action::Open(dm.clone()));
    super::a_picture_shown(&mut app);
    super::change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        std::sync::Arc::make_mut(&mut messages[0]).can_forward = true;
        state.messages = std::sync::Arc::new(messages);
    });
    let _ = crate::server_archive::save(&mut app, "i0".into());
    let state = app.client.state();
    assert_eq!(state.notice.as_deref(), Some("Saved to the archive."));
    assert_eq!(state.selected.as_deref(), Some(dm.as_str()));
    assert_eq!(state.navigation, Navigation::DirectMessages);
}

/// Turned off while the connection was down, with a line left as the status:
/// back online, the status before it is given back.
#[test]
fn a_lyric_left_as_the_status_offline_is_taken_back_though_its_turned_off() {
    use backcord_core::chat::CustomStatus;
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(InspectTools::LyricStatus, true));
    let own = CustomStatus {
        text: "busy".into(),
        ..Default::default()
    };
    super::change(&mut app, |state| {
        state.discord_online = true;
        state.discord_user = Some("1".into());
        state.custom_status = Some(own);
        state.discord_activities = vec![spotify("A Song")].into();
    });
    let _ = crate::lyrics_status::tick(&mut app, 1000);
    let _ = app.update(Message::InspectTools(InspectToolsEvent::LyricsCame(
        "A Song\nAn Artist".into(),
        Ok(backcord_core::lyrics_status::parse("[00:01.00] la")),
    )));
    let _ = crate::lyrics_status::tick(&mut app, 3000);
    let line = app.inspect_tools.lyrics.shown.clone().expect("a line");
    super::change(&mut app, |state| {
        state.discord_online = false;
        state.custom_status = Some(CustomStatus {
            text: line,
            ..Default::default()
        });
    });
    set(&mut app, Setting::On(InspectTools::LyricStatus, false));
    crate::inspect_tools::sync(&mut app);
    super::change(&mut app, |state| state.discord_online = true);
    crate::inspect_tools::sync(&mut app);
    // Given back to Discord, and so kept no more.
    let mut kept = app.layout.prefs.mq5_text.values();
    assert!(kept.all(|kept| !kept.contains("busy")));
}
