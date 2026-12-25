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
        mq5_plugins::is_on(&kept.prefs, Mq5::Archive),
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
    assert!(
        crate::mq5_regex::under(app.ctx().look.theme, block.clone()).is_none(),
        "off"
    );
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
        crate::mq5_compare::rows(app, &mut rows, "i0", 0, false);
        rows.into_iter().map(|row| row.act).collect::<Vec<_>>()
    };
    assert!(acts(&app).is_empty(), "off");
    set(&mut app, Setting::On(Mq5::ImageCompare, true));
    assert_eq!(acts(&app), [MenuAct::Mq5ComparePick]);
    let _ = crate::image_viewer::media_act(&mut app, MenuAct::Mq5ComparePick, "i0".into(), 0);
    let first = app.mq5.compare.first.clone().expect("picked");
    assert_eq!((first.name.as_str(), first.picture.width), ("a.png", 800));
    assert_eq!(acts(&app), [MenuAct::Mq5ComparePick], "not with itself");
    // Another picture is picked first: this one compares with it.
    app.mq5.compare.first = Some(crate::mq5_compare::Shot {
        item: "other".into(),
        index: 0,
        name: "b.png".into(),
        picture: flat(8, 4, [0, 255, 0, 255]),
    });
    assert_eq!(
        acts(&app),
        [MenuAct::Mq5CompareWith, MenuAct::Mq5ComparePick]
    );
    let _ = crate::image_viewer::media_act(&mut app, MenuAct::Mq5CompareWith, "i0".into(), 0);
    assert!(crate::mq5_compare::open(&app.mq5.compare));
    assert!(shows(&app, "Image Compare"));
    assert!(shows(&app, "b.png"));
    interact(&mut app, |ui| {
        ui.click("Swap").expect("the button");
    });
    assert_eq!(
        app.mq5
            .compare
            .first
            .as_ref()
            .map(|shot| shot.name.as_str()),
        Some("a.png")
    );
    // A file that came for a picture no longer picked is dropped.
    let _ = app.update(Message::Mq5(Mq5Event::CompareCame(
        "gone".into(),
        0,
        Ok(flat(2, 2, [9, 9, 9, 255])),
    )));
    assert_eq!(
        app.mq5
            .compare
            .first
            .as_ref()
            .map(|shot| shot.picture.width),
        Some(800)
    );
    interact(&mut app, |ui| {
        ui.click("Close").expect("the button");
    });
    assert!(!crate::mq5_compare::open(&app.mq5.compare));
    assert!(app.mq5.compare.first.is_some(), "the first stays picked");
    set(&mut app, Setting::On(Mq5::ImageCompare, false));
    crate::mq5::sync(&mut app);
    assert!(app.mq5.compare.first.is_none(), "turned off, it goes");
}

/// A picture's own file that comes after Swap moved it to the other side
/// still takes the place of the chat's.
#[test]
fn image_compare_file_finds_its_picture_after_swap() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mq5::ImageCompare, true));
    let shot = |item: &str| crate::mq5_compare::Shot {
        item: item.into(),
        index: 0,
        name: item.into(),
        picture: flat(8, 4, [0, 255, 0, 255]),
    };
    app.mq5.compare = crate::mq5_compare::Compare {
        first: Some(shot("one")),
        second: Some(shot("two")),
        split: 500,
    };
    let _ = app.update(Message::Mq5(Mq5Event::CompareSwap));
    for item in ["one", "two"] {
        let _ = app.update(Message::Mq5(Mq5Event::CompareCame(
            item.into(),
            0,
            Ok(flat(30, 20, [9, 9, 9, 255])),
        )));
    }
    let compare = &app.mq5.compare;
    for side in [&compare.first, &compare.second] {
        assert_eq!(side.as_ref().map(|shot| shot.picture.width), Some(30));
    }
}

/// The dialog draws the first picture left of the slider and the second
/// right of it, each cut at the split.
#[test]
fn image_compare_draws_each_picture_on_its_side() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mq5::ImageCompare, true));
    let shot = |name: &str, colour| crate::mq5_compare::Shot {
        item: name.into(),
        index: 0,
        name: name.into(),
        picture: flat(200, 100, colour),
    };
    app.mq5.compare = crate::mq5_compare::Compare {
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
    let _ = app.update(Message::Mq5(Mq5Event::CompareSplit(
        crate::mq5_compare::WHOLE,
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
        let _ = crate::mq5_lyrics::tick(app, at);
    };
    // The window wakes for a line's beginning, not each second between.
    let rests = |app: &App, at: u64| crate::mq5_lyrics::rests_until(app, at);
    tick(&mut app, 1000);
    assert_eq!(app.mq5.lyrics.song, None, "off");
    set(&mut app, Setting::On(Mq5::LyricStatus, true));
    assert_eq!(rests(&app, 1000), 0, "a new song");
    tick(&mut app, 1000);
    assert_eq!(rests(&app, 1000), 100_000, "its end, or its words come");
    assert_eq!(app.mq5.lyrics.song.as_deref(), Some("A Song\nAn Artist"));
    assert_eq!(app.mq5.lyrics.shown, None, "its words haven't come yet");
    let lines = backcord_core::mq5_lyrics::parse("[00:02.00] one\n[00:05.00] two\n[00:08.00]");
    let _ = app.update(Message::Mq5(Mq5Event::LyricsCame(
        "Another\nSong".into(),
        Ok(lines.clone()),
    )));
    assert!(app.mq5.lyrics.lines.is_none(), "another song's are dropped");
    let _ = app.update(Message::Mq5(Mq5Event::LyricsCame(
        "A Song\nAn Artist".into(),
        Ok(lines),
    )));
    assert_eq!(
        mq5_plugins::text_of(&app.layout.prefs, crate::mq5_lyrics::SAID),
        "A Song — 3 lines"
    );
    assert_eq!(rests(&app, 1000), 0, "they came");
    tick(&mut app, 1000);
    assert_eq!(app.mq5.lyrics.shown.as_deref(), Some("♪"));
    assert_eq!(app.mq5.lyrics.before, Some(Some(before)));
    assert_eq!(rests(&app, 1000), 2000, "till the next line");
    assert_eq!(rests(&app, 2500), 0, "it began");
    tick(&mut app, 2500);
    assert_eq!(app.mq5.lyrics.shown.as_deref(), Some("♪ one"));
    assert_eq!(rests(&app, 2500), 5000);
    set(
        &mut app,
        Setting::Text(crate::mq5_lyrics::MARK, "🎵".into()),
    );
    tick(&mut app, 6000);
    assert_eq!(app.mq5.lyrics.shown.as_deref(), Some("🎵 two"));
    tick(&mut app, 9000);
    assert_eq!(app.mq5.lyrics.shown.as_deref(), Some("🎵"));
    // The song over, nothing is followed and the status is given back.
    tick(&mut app, 100_000);
    assert_eq!(app.mq5.lyrics.shown, None);
    assert_eq!(app.mq5.lyrics.before, None);
    // A song without timed words leaves the status alone.
    tick(&mut app, 1000);
    let _ = app.update(Message::Mq5(Mq5Event::LyricsCame(
        "A Song\nAn Artist".into(),
        Err("This song has no timed lyrics on lrclib.net.".into()),
    )));
    tick(&mut app, 3000);
    assert_eq!(app.mq5.lyrics.shown, None);
    assert!(app.mq5.lyrics.song.is_some(), "not asked for again");
    // Turned off while a line shows, it stops at the next change.
    let _ = app.update(Message::Mq5(Mq5Event::LyricsCame(
        "A Song\nAn Artist".into(),
        Ok(backcord_core::mq5_lyrics::parse("[00:01.00] la")),
    )));
    tick(&mut app, 3000);
    assert_eq!(app.mq5.lyrics.shown.as_deref(), Some("🎵 la"));
    set(&mut app, Setting::On(Mq5::LyricStatus, false));
    crate::mq5::sync(&mut app);
    assert_eq!(app.mq5.lyrics.shown, None);
    assert_eq!(app.mq5.lyrics.song, None);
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
        let _ = crate::mq5_lyrics::tick(app, at);
    };
    let sing = |app: &mut App, user: &str, mine: &str| {
        super::change(app, |state| {
            state.discord_online = true;
            state.discord_user = Some(user.into());
            state.custom_status = status(mine);
            state.discord_activities = vec![spotify("A Song")].into();
        });
        tick(app, 1000);
        let _ = app.update(Message::Mq5(Mq5Event::LyricsCame(
            "A Song\nAn Artist".into(),
            Ok(backcord_core::mq5_lyrics::parse("[00:01.00] la")),
        )));
        tick(app, 3000);
    };
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mq5::LyricStatus, true));
    sing(&mut app, "1", "one's");
    assert_eq!(app.mq5.lyrics.before, Some(status("one's")));
    // The song ends offline: nothing could be given back yet.
    super::change(&mut app, |state| {
        state.discord_online = false;
        state.discord_activities = Vec::new().into();
    });
    tick(&mut app, 4000);
    assert_eq!(app.mq5.lyrics.before, Some(status("one's")));
    // Another account is switched to, and sings too.
    sing(&mut app, "2", "two's");
    assert_eq!(app.mq5.lyrics.before, Some(status("two's")));
    // Back and forth in one song: the line the first still has isn't what it's
    // to be given back.
    sing(&mut app, "1", "♪ la");
    assert_eq!(app.mq5.lyrics.before, Some(status("one's")));
    sing(&mut app, "2", "two's");
    assert_eq!(app.mq5.lyrics.before, Some(status("two's")));
    super::change(&mut app, |state| {
        state.discord_activities = Vec::new().into();
    });
    tick(&mut app, 4000);
    assert_eq!(app.mq5.lyrics.before, None, "given back");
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
    assert!(!crate::mq5::media(&app.layout.prefs));
    set(&mut app, Setting::On(Mq5::MediaControls, true));
    assert!(crate::mq5::media(&app.layout.prefs));
    dialog(&mut app, Mq5::MediaControls);
    assert!(shows(&app, "NOW PLAYING"));
    assert!(shows(&app, "Previous"));
    assert!(shows(&app, "Next"));
    assert_eq!(
        PluginGroup::of(&Pref::Mq5(Setting::On(Mq5::MediaControls, true))),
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
    assert!(crate::mq5_archive::row(&app, "i0").is_none(), "off");
    set(&mut app, Setting::On(Mq5::Archive, true));
    assert!(crate::mq5_archive::row(&app, "i0").is_none(), "none chosen");
    set(
        &mut app,
        Setting::Text(crate::mq5_archive::ARCHIVE, "elsewhere".into()),
    );
    assert!(crate::mq5_archive::row(&app, "i0").is_some());
    // A channel that can't take it: said, and nothing is left half done.
    let _ = crate::mq5_archive::save(&mut app, "i0".into());
    assert!(app.client.state().forwarding.is_none());
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some(
            "The archive can't take this message: choose its channel again in Server Archive's settings."
        )
    );
    dialog(&mut app, Mq5::Archive);
    assert!(shows(&app, "A channel this account can't see now."));
    interact(&mut app, |ui| {
        ui.click("Use the Open Channel").expect("the button");
    });
    assert_eq!(
        stored(&folder)["mq5_text"]["archive_room"],
        open_room.as_str()
    );
    assert!(
        crate::mq5_archive::row(&app, "i0").is_none(),
        "not in the archive itself"
    );
    interact(&mut app, |ui| {
        ui.click("Forget It").expect("the button");
    });
    assert_eq!(crate::mq5_archive::archive(&app.layout.prefs), None);
}
