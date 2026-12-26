//! The plug-ins of `settings/pages/reply_extras_page.rs` and `reply_extras.rs`.

use std::sync::Arc;

use backcord_iced_kit::piece::{Mark, Select};

use super::{interact, preview, right_click, shows};
use crate::{
    app::{App, Message},
    reply_extras::{self, Event as ReplyExtrasEvent},
    settings::{
        Event, PluginGroup, Pref, Section,
        reply_extras_page::{self, ReplyExtras, Setting},
    },
};

const RILEYS: &str = "Yep. I should be free after dinner.";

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
    let _ = app.settings_apply(Event::Pref(Pref::ReplyExtras(setting)));
}

fn item_of(app: &App, text: &str) -> String {
    app.client
        .state()
        .messages
        .iter()
        .find(|message| message.body == text)
        .map(|message| message.item.clone())
        .expect("the message")
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_reply_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in ReplyExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!reply_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::ReplyExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(reply_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq3_on"][plugin.key()], true);
    }
    set(
        &mut app,
        Setting::Text(reply_extras_page::SPEECH_VOICE, "Roberto".into()),
    );
    assert_eq!(stored(&folder)["mq3_text"]["speech_voice"], "Roberto");
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        reply_extras_page::is_on(&kept.prefs, ReplyExtras::GifFrames),
        "after a restart"
    );
}

/// Some of a message's text selected, by its first line's letters.
fn select(app: &mut App, text: &str, letters: std::ops::Range<usize>) {
    let item: Arc<str> = item_of(app, text).into();
    let row = crate::timeline::row_of(app, &item).expect("its row");
    let at = |index| Mark {
        row,
        part: 2,
        line: 0,
        index,
    };
    crate::timeline::selection::select(app, Select::Start(at(letters.start), item.clone()));
    crate::timeline::selection::select(app, Select::To(at(letters.end), item));
    crate::timeline::selection::select_end(app);
}

/// Reply with Quote: with part of a message selected, its menu's row
/// replies to it with that part quoted before what's written.
#[test]
fn reply_with_quote_quotes_what_is_selected_of_the_message() {
    let (mut app, _folder) = preview();
    select(&mut app, RILEYS, 5..18);
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(!shows(&app, "Reply with Quote"), "off");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));

    set(&mut app, Setting::On(ReplyExtras::ReplyQuote, true));
    // Nothing selected: no row.
    app.timeline.selection = None;
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(!shows(&app, "Reply with Quote"), "nothing selected");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));

    select(&mut app, RILEYS, 5..18);
    assert_eq!(
        crate::timeline::selection::selected_in(&app, &item_of(&app, RILEYS)).as_deref(),
        Some("I should be f")
    );
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Reply with Quote").expect("Reply with Quote");
    });
    assert!(app.win.menu.is_none());
    assert_eq!(app.composer.draft.text(), "> I should be f\n");
    assert!(app.timeline.selection.is_none());
    let item = item_of(&app, RILEYS);
    assert!(
        matches!(
            app.client.state().compose(),
            Some(backcord_core::application::Compose::Reply { item: to, .. }) if *to == item
        ),
        "a reply to the message"
    );
}

/// Text to Speech File: its command alone asks for the text, and what
/// went wrong is said.
#[test]
fn the_speech_command_asks_for_its_text_and_says_what_went_wrong() {
    let (mut app, folder) = preview();
    assert!(
        reply_extras::speech(&mut app, "/wav hello").is_none(),
        "off"
    );
    set(&mut app, Setting::On(ReplyExtras::SpeechFile, true));
    assert!(reply_extras::speech(&mut app, "hello /wav").is_none());
    assert!(reply_extras::speech(&mut app, "/wav").is_some());
    assert!(shows(&app, "Write what to say after /wav."));

    // The preview stages no files: a file made there changes nothing.
    let file = folder.path().join("speech-1.wav");
    std::fs::write(&file, b"RIFF").expect("written");
    let room = app.client.state().selected.clone().expect("a room open");
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Spoken(
        room.clone(),
        "/wav hello".into(),
        Ok(file),
    )));
    assert!(app.client.state().staged().is_empty());
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Spoken(
        room,
        "/wav hello".into(),
        Err("No voice here: install espeak-ng.".into()),
    )));
    assert!(shows(&app, "No voice here: install espeak-ng."));
    assert_eq!(
        app.client.state().draft(),
        "/wav hello",
        "its text comes back"
    );
}

/// GIF Frame Viewer: its dialog counts the frames, steps round them and
/// closes.
#[test]
fn the_frame_viewer_steps_through_a_gif() {
    let (mut app, _folder) = preview();
    let gif = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    );
    let bytes: Arc<[u8]> = std::fs::read(gif).expect("the fixture").into();
    let read = reply_extras::read_gif(bytes.clone()).expect("a GIF");
    let opening = reply_extras::open_empty(&mut app, "hello");
    assert!(reply_extras::open(&app.reply_extras));
    assert!(shows(&app, "Frame by Frame") && shows(&app, "Loading the GIF..."));
    // Another opening's answer isn't this one's.
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Gif(
        opening + 1,
        Ok(read.clone()),
    )));
    assert!(shows(&app, "Loading the GIF..."));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Gif(
        opening,
        Ok(read),
    )));
    let count = app.reply_extras.frames.as_ref().expect("open").count;
    assert!(count > 1);
    assert!(shows(&app, &format!("Frame 1 of {count}")));
    assert!(shows(&app, "Save This Frame"));

    // Back from the first is the last; its picture follows.
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::FrameStep(-1)));
    assert!(shows(&app, &format!("Frame {count} of {count}")));
    let last = reply_extras::read_frame(&bytes, count - 1);
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Frame(
        opening,
        count - 1,
        last,
    )));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::FrameTo(1)));
    assert!(shows(&app, &format!("Frame 2 of {count}")));
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    assert_eq!(app.reply_extras.frames.as_ref().expect("open").index, 2);

    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Close));
    assert!(!reply_extras::open(&app.reply_extras));
    // A GIF that can't be read says so.
    let opening = reply_extras::open_empty(&mut app, "broken");
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Gif(
        opening,
        reply_extras::read_gif(Arc::from(&b"no"[..])),
    )));
    assert!(shows(&app, "This GIF couldn't be read."));
    // Nor is one read that claims a size no GIF has.
    assert!(reply_extras::read_gif(Arc::from(&b"GIF89a\xff\xff\xff\xff\0\0\0;"[..])).is_err());
}

/// Mermaid Diagrams: a message's mermaid block is asked for once, and its
/// picture shows under the message when it comes.
#[test]
fn a_mermaid_block_is_asked_for_and_drawn_under_its_message() {
    use crate::mermaid;
    let (mut app, _folder) = preview();
    let code = "```mermaid\ngraph TD\n  A-->B\n```";
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        code.to_owned(),
        code.len(),
    );
    app.client
        .dispatch(backcord_core::application::Action::Send);
    let _ = app.sync();
    assert!(
        app.client
            .state()
            .messages
            .iter()
            .any(|message| message.body.contains("graph TD")),
        "the block is in the timeline"
    );
    assert_eq!(mermaid::counts(), (0, 0), "off");

    set(&mut app, Setting::On(ReplyExtras::Mermaid, true));
    let _ = app.sync();
    let asking = mermaid::asking();
    assert_eq!(asking.len(), 1);
    assert!(shows(&app, "Drawing the diagram..."));
    let _ = app.sync();
    assert_eq!(mermaid::counts(), (1, 0), "asked for once");

    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Diagram(
        asking[0],
        "https://mermaid.ink/img/x".into(),
        Err("The site answered 400 Bad Request.".into()),
    )));
    assert!(shows(
        &app,
        "Diagram not drawn: The site answered 400 Bad Request."
    ));

    // Another look is another picture.
    set(
        &mut app,
        Setting::Text(reply_extras_page::MERMAID_LOOK, "light".into()),
    );
    let _ = app.sync();
    let asking = mermaid::asking();
    assert_eq!(asking.len(), 1);
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Diagram(
        asking[0],
        "https://mermaid.ink/img/x".into(),
        Ok(reply_extras::Frame {
            width: 2,
            height: 1,
            rgba: vec![255; 8],
        }),
    )));
    assert_eq!(mermaid::counts(), (2, 1));
    assert!(!shows(&app, "Drawing the diagram..."));
}

/// The text a message's row shows.
fn shown_text(app: &App, holding: &str) -> String {
    let row = app
        .timeline
        .messages
        .iter()
        .position(|message| message.body.contains(holding))
        .expect("the message");
    app.timeline.looks[row].body.body.plain()
}

/// Game Mentions: a game's mention shows as a chip with the game's name
/// once Discord named it, its click opens the game's profile, and the
/// search writes a mention in the composer.
#[test]
fn a_game_mention_is_a_chip_that_opens_the_games_profile() {
    use backcord_core::chat::{Event as CoreEvent, GameAsk, GameInfo};
    let (mut app, _folder) = preview();
    let written = "play <@$7> zanzibar";
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        written.to_owned(),
        written.len(),
    );
    app.client
        .dispatch(backcord_core::application::Action::Send);
    let _ = app.sync();
    assert_eq!(shown_text(&app, "zanzibar"), written, "off");

    set(&mut app, Setting::On(ReplyExtras::GameMentions, true));
    let _ = app.sync();
    assert_eq!(shown_text(&app, "zanzibar"), "play @Unknown Game zanzibar");

    let game = GameInfo {
        id: "7".into(),
        name: "Starfall Tactics".into(),
        summary: "Fleets in space.".into(),
        publishers: vec!["Orbit Games".into()],
        developers: vec!["Deep Works".into()],
        released: Some("2019-04-02".into()),
        links: vec!["https://starfall.example/".into()],
    };
    app.client.apply(CoreEvent::Games {
        ask: GameAsk::Named(vec!["7".into()]),
        games: Ok(vec![game]),
    });
    let _ = app.sync();
    assert_eq!(
        shown_text(&app, "zanzibar"),
        "play @Starfall Tactics zanzibar"
    );

    // The chip's click.
    let _ = app.update(Message::Link(
        format!("{}7", crate::game_mentions::LINK),
        iced::Point::ORIGIN,
    ));
    assert!(reply_extras::open(&app.reply_extras));
    for words in [
        "Starfall Tactics",
        "Fleets in space.",
        "Publisher: Orbit Games",
        "Developer: Deep Works",
        "Released: 2019-04-02",
        "starfall.example",
        "Copy Mention",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Close));
    assert!(!reply_extras::open(&app.reply_extras));

    // A game Discord doesn't know.
    app.client.apply(CoreEvent::Games {
        ask: GameAsk::Named(vec!["9".into()]),
        games: Ok(Vec::new()),
    });
    let _ = app.update(Message::Link(
        format!("{}9", crate::game_mentions::LINK),
        iced::Point::ORIGIN,
    ));
    assert!(shows(&app, "Game could not be found."));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Close));

    // Mention a Game, from the composer's + menu.
    let _ = app.update(Message::Write(crate::composer::Event::PlusMenu));
    interact(&mut app, |ui| {
        ui.click("Mention a Game").expect("Mention a Game");
    });
    assert!(shows(&app, "Write two letters or more of the game's name."));
    let query = |app: &mut App, typed: &str| {
        let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Game(
            crate::game_mentions::Event::Query(typed.into()),
        )));
    };
    query(&mut app, "Sta");
    assert!(shows(&app, "Searching..."));
    // An answer to something else typed isn't this search's.
    app.client.apply(CoreEvent::Games {
        ask: GameAsk::Search("st".into()),
        games: Ok(Vec::new()),
    });
    assert!(shows(&app, "Searching..."));
    app.client.apply(CoreEvent::Games {
        ask: GameAsk::Search("sta".into()),
        games: Ok(vec![GameInfo {
            id: "7".into(),
            name: "Starfall Tactics".into(),
            ..GameInfo::default()
        }]),
    });
    interact(&mut app, |ui| {
        ui.click("Starfall Tactics").expect("the game found");
    });
    assert!(!reply_extras::open(&app.reply_extras));
    assert_eq!(app.composer.draft.text(), "<@$7> ");
    // What the search gave didn't replace the game's own object.
    let _ = app.update(Message::Link(
        format!("{}7", crate::game_mentions::LINK),
        iced::Point::ORIGIN,
    ));
    assert!(shows(&app, "Fleets in space."));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Close));

    set(&mut app, Setting::On(ReplyExtras::GameMentions, false));
    let _ = app.sync();
    assert_eq!(shown_text(&app, "zanzibar"), written, "off again");
}

/// Saved Groups: a group DM that goes from the list is kept as a copy with
/// the messages loaded of it, shown from the card's settings and forgotten
/// from there.
#[test]
fn a_group_that_goes_is_saved_with_its_loaded_messages() {
    use backcord_core::network::Network;
    let (mut app, folder) = preview();
    // A group DM: the preview's open room, made one.
    let dm = app.client.state().selected.clone().expect("a room open");
    let rooms = &mut app.client.app.state.rooms;
    let at = rooms.iter().position(|room| room.id == dm).expect("listed");
    let mut group = (*rooms[at]).clone();
    group.network = Network::Discord;
    group.direct = true;
    group.person = None;
    group.request = false;
    group.name = "Hikers".into();
    rooms[at] = std::sync::Arc::new(group);
    let _ = app.sync();
    let loaded = app.timeline.messages.len();
    assert!(loaded > 0, "the DM has messages");

    // Off, a group that goes leaves nothing.
    let _ = app.sync();
    set(&mut app, Setting::On(ReplyExtras::SavedGroups, true));
    let _ = app.sync();
    assert!(crate::saved_groups::saved(folder.path()).is_empty());

    app.client.app.state.rooms.retain(|room| room.id != dm);
    let _ = app.sync();
    let saved = crate::saved_groups::saved(folder.path());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Hikers");
    assert_eq!(saved[0].lines.len(), loaded.min(200));
    let first = saved[0].lines[0].clone();
    let kept: Vec<crate::saved_groups::Saved> = serde_json::from_slice(
        &std::fs::read(folder.path().join(crate::saved_groups::FILE)).expect("the file"),
    )
    .expect("read");
    assert_eq!(kept, saved, "kept in the data folder");
    let _ = app.sync();
    assert_eq!(crate::saved_groups::saved(folder.path()).len(), 1, "once");

    // Its card's settings list it; Open shows the copy over the chat.
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Saved Groups".into(),
    )));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::ReplyExtras(ReplyExtras::SavedGroups),
    ))));
    assert!(shows(&app, "SAVED GROUPS") && shows(&app, "Hikers"));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Group(
        crate::saved_groups::Event::Open(saved[0].key()),
    )));
    assert!(reply_extras::open(&app.reply_extras));
    assert!(
        shows(&app, "Hikers") && shows(&app, &first.body),
        "{first:?}"
    );
    assert!(shows(&app, "Copy All"));
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Group(
        crate::saved_groups::Event::Forget(saved[0].key()),
    )));
    assert!(!reply_extras::open(&app.reply_extras));
    assert!(crate::saved_groups::saved(folder.path()).is_empty());
}

/// Saved Groups' card lists the copies kept with the plug-in off as well.
#[test]
fn saved_groups_are_listed_with_the_plugin_off() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    let kept = [crate::saved_groups::Saved {
        account: String::new(),
        id: "g1".into(),
        name: "Hikers".into(),
        members: 3,
        at: 0,
        lines: Vec::new(),
    }];
    std::fs::write(
        folder.path().join(crate::saved_groups::FILE),
        serde_json::to_vec(&kept).expect("written"),
    )
    .expect("the file");
    let mut app = super::start(&folder, true);
    let _ = app.sync();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Saved Groups".into(),
    )));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::ReplyExtras(ReplyExtras::SavedGroups),
    ))));
    assert!(shows(&app, "Hikers"));
    assert!(!shows(&app, "No group saved yet."));
}

/// Copies that can't be read now are tried again after a while, not at each
/// change in the window.
#[test]
fn saved_groups_that_wont_read_arent_asked_for_at_each_change() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    let file = folder.path().join(crate::saved_groups::FILE);
    // A folder in the file's place is an error, not no file.
    std::fs::create_dir(&file).expect("in the way");
    assert!(crate::saved_groups::saved(folder.path()).is_empty());
    std::fs::remove_dir(&file).expect("out of the way");
    std::fs::write(&file, b"[{\"account\":").expect("a broken file");
    assert!(crate::saved_groups::saved(folder.path()).is_empty());
    assert!(file.exists(), "not read again yet, or it'd be set aside");
}

/// Saved Groups' file that doesn't read is set aside, not written over.
#[test]
fn a_broken_file_of_saved_groups_is_set_aside() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    let file = folder.path().join(crate::saved_groups::FILE);
    std::fs::write(&file, b"[{\"account\":").expect("the file");
    assert!(crate::saved_groups::saved(folder.path()).is_empty());
    assert!(!file.exists());
    assert!(file.with_extension("json.broken").exists());
}

/// Save This Frame: a place chosen after another GIF was opened doesn't
/// take that one's frame.
#[test]
fn a_frame_is_saved_from_the_gif_it_was_asked_of() {
    let (mut app, folder) = preview();
    let gif = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    );
    let bytes: Arc<[u8]> = std::fs::read(gif).expect("the fixture").into();
    let first = reply_extras::open_empty(&mut app, "first");
    let second = reply_extras::open_empty(&mut app, "second");
    let _ = app.update(Message::ReplyExtras(ReplyExtrasEvent::Gif(
        second,
        reply_extras::read_gif(bytes),
    )));
    let mut saving = |opening| {
        let path = folder.path().join("frame.png");
        reply_extras::update(
            &mut app,
            ReplyExtrasEvent::FramePath(opening, 0, Some(path)),
        )
        .units()
    };
    assert_eq!(saving(first), 0, "the first GIF is gone");
    assert_eq!(saving(second), 1);
}
