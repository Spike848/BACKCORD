//! The soundboard: its search, its keys, a sound's menu, and the echo of what
//! was played.

use backcord_core::voice;

use super::{calls::in_call, interact, shows};
use crate::{
    app::App,
    call::{Event, Popup},
};

/// In the preview's call, its soundboard open on a server's sounds and
/// Discord's own.
fn soundboard_open() -> (App, tempfile::TempDir) {
    let (mut app, folder, _) = in_call();
    let sound = |id: &str, name: &str, emoji: &str, guild: Option<&str>| voice::SoundChoice {
        id: id.into(),
        name: name.into(),
        emoji: emoji.into(),
        picture: None,
        favorite: false,
        guild: guild.map(Into::into),
        volume: 100,
        added_by: None,
    };
    let groups = vec![
        voice::SoundGroup {
            name: "Cafe Crew".into(),
            sounds: vec![
                sound("1", "Crème Brûlée", "", Some("10")),
                sound("2", "Quack", "🦆", Some("10")),
            ],
            server: Some("10".into()),
        },
        voice::SoundGroup {
            name: "Default".into(),
            sounds: vec![
                sound("3", "Airhorn", "📯", None),
                sound("4", "Toot", "🎺", None),
            ],
            server: None,
        },
    ];
    app.client.app.state.voice.soundboard = Some(std::sync::Arc::from(groups));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Soundboard));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    (app, folder)
}

/// In a server's call the soundboard lists its most played sounds first,
/// under Discord's "Top Sounds in {guildName}".
#[test]
fn the_soundboard_names_the_servers_top_sounds() {
    let (mut app, _folder) = soundboard_open();
    // The call in a Discord server's voice channel.
    let state = &mut app.client.app.state;
    std::sync::Arc::make_mut(&mut state.servers[0]).id = backcord_core::discord::server_id("10");
    state.voice.room = Some(backcord_core::discord::room_id("10", "20"));
    let name = state.servers[0].name.clone();
    let mut groups = app
        .client
        .app
        .state
        .voice
        .soundboard
        .as_deref()
        .unwrap()
        .to_vec();
    groups.insert(
        0,
        voice::SoundGroup {
            name: voice::TOP_SOUNDS.into(),
            sounds: vec![groups[0].sounds[1].clone()],
            server: None,
        },
    );
    app.client.app.state.voice.soundboard = Some(std::sync::Arc::from(groups));
    assert!(shows(
        &app,
        &format!("TOP SOUNDS IN {}", name.to_uppercase())
    ));
}

/// Clicks the soundboard's search and types `typed` into it.
fn type_in_soundboard(app: &mut App, typed: &str) {
    use crate::call::popups::soundboard::BOARD_FIELD;
    interact(app, |ui| {
        ui.click(iced::widget::Id::new(BOARD_FIELD))
            .expect("the soundboard's search");
        ui.typewrite(typed);
    });
}

/// As Discord's soundboard: typing lists the sounds whose name, or whose
/// emoji's name, holds what's typed, whatever the case or accents, in
/// every group; a group with none goes, and its button on the rail with
/// it; with no match, the board says so.
#[test]
fn typing_in_the_soundboards_search_lists_the_sounds_that_match() {
    let (mut app, _folder) = soundboard_open();
    assert!(shows(&app, "Quack") && shows(&app, "Airhorn"));
    type_in_soundboard(&mut app, "CREME");
    assert_eq!(app.call.board_query.text(), "CREME");
    assert!(shows(&app, "Crème Brûlée"));
    for gone in ["Quack", "Airhorn", "Toot", "DEFAULT"] {
        assert!(!shows(&app, gone), "{gone} isn't listed");
    }
    // By the emoji's name, in another group.
    app.call.board_query.reset("trumpet");
    assert!(shows(&app, "Toot") && shows(&app, "DEFAULT"));
    assert!(!shows(&app, "CAFE CREW") && !shows(&app, "Crème Brûlée"));
    // The rail's group alone, while it matches.
    let groups = app.client.state().voice.soundboard.as_deref().unwrap();
    let crew = groups
        .iter()
        .find(|group| group.name == "Cafe Crew")
        .map(crate::call::popups::soundboard::group_key);
    assert!(crew.is_some());
    let _ = crate::call::update(&mut app, Event::BoardGroup(crew));
    assert!(shows(&app, "Toot"), "Cafe Crew matches nothing: all show");
    app.call.board_query.reset("qu");
    assert!(shows(&app, "Quack") && !shows(&app, "Toot"));
    app.call.board_query.reset("zzz");
    assert!(shows(&app, "No sounds match \"zzz\"."));
    assert!(!shows(&app, "Quack") && !shows(&app, "Airhorn"));
    // Clear empties it.
    let _ = crate::call::update(&mut app, Event::BoardClear);
    assert!(app.call.board_query.is_empty());
    assert!(shows(&app, "Quack"));
}

/// Escape in the soundboard's search empties it first, then closes the
/// soundboard; so does an Escape it didn't take. It opens empty again.
#[test]
fn escape_in_the_soundboard_clears_its_search_then_closes_it() {
    use iced::keyboard::{self, key};
    let (mut app, _folder) = soundboard_open();
    type_in_soundboard(&mut app, "quack");
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new(
            crate::call::popups::soundboard::BOARD_FIELD,
        ))
        .expect("the search");
        ui.tap_key(keyboard::Key::Named(key::Named::Escape));
    });
    assert!(app.call.board_query.is_empty(), "the first Escape clears");
    assert_eq!(app.call.popup, Some(Popup::Soundboard), "and keeps it open");
    let _ = crate::call::update(&mut app, Event::BoardField(crate::field::Event::Escape));
    assert_eq!(app.call.popup, None, "the next closes it");
    // An Escape no field took, the same.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Soundboard));
    app.call.board_query.reset("air");
    let escape = || {
        crate::app::Message::Key(
            keyboard::Key::Named(key::Named::Escape),
            keyboard::Modifiers::default(),
        )
    };
    let _ = app.update(escape());
    assert!(app.call.board_query.is_empty());
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    let _ = app.update(escape());
    assert_eq!(app.call.popup, None);
    // Reopened, its search is empty.
    app.call.board_query.reset("air");
    let _ = crate::call::update(&mut app, Event::Open(Popup::Soundboard));
    assert!(app.call.board_query.is_empty());
}

/// Enter in the soundboard's search plays the first sound it lists, and
/// the soundboard stays open; with nothing typed, or deafened, none.
#[test]
fn enter_in_the_soundboards_search_plays_the_first_match() {
    use crate::call::popups::soundboard::first_match;
    use iced::keyboard::{self, key};
    let (mut app, _folder) = soundboard_open();
    assert_eq!(first_match(app.ctx()), None, "nothing typed");
    let sent = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click(iced::widget::Id::new(
            crate::call::popups::soundboard::BOARD_FIELD,
        ))
        .expect("the search");
        ui.typewrite("a");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
        ui.into_messages().collect::<Vec<_>>()
    };
    assert!(sent.iter().any(|message| matches!(
        message,
        crate::app::Message::Call(Event::BoardField(crate::field::Event::Send))
    )));
    // Quack and Airhorn hold an "a"; Cafe Crew lists first.
    assert_eq!(first_match(app.ctx()).as_deref(), Some("2"), "Quack");
    for message in sent {
        let _ = app.update(message);
    }
    assert_eq!(app.call.popup, Some(Popup::Soundboard), "it stays open");
    app.call.board_query.reset("toot");
    assert_eq!(first_match(app.ctx()).as_deref(), Some("4"));
    app.client.app.state.voice.deafened = true;
    assert_eq!(first_match(app.ctx()), None, "deafened, none plays");
}

/// The arrows go among the soundboard's sounds, two to a row in each group,
/// from the search and back to it; Enter plays the one chosen, and typing
/// lets go of it.
#[test]
fn the_arrows_step_through_the_soundboards_sounds() {
    use crate::{
        call::popups::soundboard::{board_keyed, first_match, step},
        picker::kit::Way,
    };
    use iced::keyboard::{self, key};
    // Three sounds, then two: rows of 0 1, 2, 3 4.
    let groups = [3, 2];
    assert_eq!(step(&groups, None, Way::Down), Some(0));
    assert_eq!(step(&groups, None, Way::Up), None);
    assert_eq!(step(&groups, Some(1), Way::Down), Some(2), "a short row");
    assert_eq!(step(&groups, Some(2), Way::Down), Some(3));
    assert_eq!(step(&groups, Some(4), Way::Down), Some(4), "the last row");
    assert_eq!(step(&groups, Some(4), Way::Right), Some(4), "the last");
    assert_eq!(step(&groups, Some(4), Way::Up), Some(2));
    assert_eq!(step(&groups, Some(1), Way::Up), None, "to the search");
    assert_eq!(
        step(&groups, Some(99), Way::Left),
        Some(3),
        "a shorter list"
    );
    assert_eq!(step(&[], Some(0), Way::Down), None);
    let (mut app, _folder) = soundboard_open();
    for sound in ["Airhorn", "Toot"] {
        assert!(super::tabs_to(&app, sound), "Tab reaches {sound} too");
    }
    let press = |named| {
        crate::app::Message::Key(keyboard::Key::Named(named), keyboard::Modifiers::default())
    };
    let _ = app.update(press(key::Named::ArrowDown));
    assert_eq!(first_match(app.ctx()).as_deref(), Some("1"));
    let _ = app.update(press(key::Named::ArrowRight));
    let _ = app.update(press(key::Named::ArrowDown));
    assert_eq!(first_match(app.ctx()).as_deref(), Some("4"), "Toot");
    assert!(shows(&app, "Toot"), "ringed, it still shows");
    app.call.board_query.reset("air");
    assert_eq!(board_keyed(&app.call), None, "typing lets go of it");
    assert_eq!(first_match(app.ctx()).as_deref(), Some("3"));
}

/// The soundboard's button suggests sounds as Phoenix's quick access does:
/// those played most first, then the soundboard's own order; See All opens
/// the soundboard, and the button again closes it.
#[test]
fn the_soundboards_button_suggests_sounds_and_see_all_opens_the_soundboard() {
    let (mut app, _folder) = soundboard_open();
    let _ = crate::call::update(&mut app, Event::Close);
    app.client.app.state.voice.played_sounds = std::sync::Arc::from(["4".to_owned()]);
    let suggested: Vec<String> =
        crate::call::popups::soundboard::suggested(&app.client.state().voice)
            .iter()
            .map(|sound| sound.id.clone())
            .collect();
    assert_eq!(suggested, ["4", "1", "2", "3"]);
    let _ = crate::call::update(&mut app, Event::Open(Popup::QuickSounds));
    assert_eq!(app.call.popup, Some(Popup::QuickSounds));
    assert!(shows(&app, "Suggested Sounds") && shows(&app, "See All"));
    assert!(shows(&app, "Toot"));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Soundboard));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    let _ = crate::call::update(&mut app, Event::Open(Popup::QuickSounds));
    assert_eq!(
        app.call.popup, None,
        "the button closes what See All opened"
    );
}

/// A right click on a sound opens its menu, as Phoenix's: Download Sound
/// and Copy Sound ID; its entrance sound choices need Nitro.
#[test]
fn a_sounds_menu_offers_download_and_its_id() {
    let (mut app, _folder) = soundboard_open();
    assert!(!shows(&app, "Copy Sound ID"));
    let _ = crate::call::update(&mut app, Event::SoundMenu(Some("2".into())));
    assert!(shows(&app, "Download Sound") && shows(&app, "Copy Sound ID"));
    assert!(
        !shows(&app, "Set as Global Entrance Sound"),
        "without Nitro"
    );
    let _ = crate::call::update(&mut app, Event::CopySoundId("2".into()));
    assert_eq!(app.call.board_menu, None, "a choice closes it");
    let _ = crate::call::update(&mut app, Event::SoundMenu(Some("2".into())));
    let _ = crate::call::update(&mut app, Event::Close);
    assert_eq!(app.call.board_menu, None, "so does closing the soundboard");
}

/// The soundboard's Upload a Sound opens Phoenix's form, whose server is
/// chosen among those this account may add sounds to: none in the
/// preview. Never mind closes it.
#[test]
fn the_soundboards_upload_form_opens_and_closes() {
    let (mut app, _folder) = soundboard_open();
    let _ = crate::call::update(&mut app, Event::UploadSound);
    let _ = app.sync();
    assert!(app.client.state().call_sound.is_some());
    assert_eq!(app.call.popup, None, "the soundboard closes for it");
    assert!(shows(&app, "Upload a Sound") && shows(&app, "No Servers Available"));
    assert!(shows(&app, "Sound Volume"));
    let _ = app.update(crate::app::Message::ServerDialog(
        crate::server_dialogs::Event::CallSound(backcord_core::application::CallSoundInput::Form(
            backcord_core::application::SoundInput::Close,
        )),
    ));
    assert!(app.client.state().call_sound.is_none());
    assert!(!shows(&app, "Upload a Sound"));
}

/// The echo says where its sound is from, in Discord's words.
#[test]
fn an_echo_says_where_its_sound_is_from() {
    let (app, _folder) = soundboard_open();
    let origin = |origin| crate::call::popups::soundboard::origin(app.ctx(), &origin);
    assert_eq!(
        origin(voice::Origin::Discord),
        Some(("Discord Default".into(), "This sound can be used anywhere."))
    );
    assert_eq!(
        origin(voice::Origin::Private),
        Some((
            "Private Server".into(),
            "This sound is from an invite-only server."
        ))
    );
    assert_eq!(
        origin(voice::Origin::Discoverable {
            guild: "5".into(),
            name: "Far Club".into(),
        }),
        Some((
            "Far Club".into(),
            "This sound is from a discoverable server."
        ))
    );
    assert_eq!(origin(voice::Origin::Looking("5".into())), None);
}

/// A sound played in the call shows over the stage, as Discord's echo:
/// its name and how many times, while its combo lasts.
#[test]
fn a_sound_played_shows_for_playing_again_while_its_combo_lasts() {
    let (mut app, _folder) = soundboard_open();
    let _ = crate::call::update(&mut app, Event::Close);
    let quack = app.client.state().voice.soundboard.as_ref().unwrap()[0].sounds[1].clone();
    let now = std::time::Instant::now();
    app.client
        .app
        .state
        .voice
        .echo(quack.clone(), voice::Origin::Discord, "ann", now);
    app.client
        .app
        .state
        .voice
        .echo(quack, voice::Origin::Discord, "bob", now);
    assert!(shows(&app, "Quack") && shows(&app, "×2"));
    app.client
        .app
        .state
        .voice
        .forget_echoes(now + voice::ECHO_LASTS);
    assert!(!shows(&app, "Quack"));
}

/// Who played a sound, as Discord's echo's tooltip says it.
#[test]
fn the_echo_says_who_played_the_sound() {
    use crate::call::popups::soundboard::played_by;
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(played_by(&names(&["Ann"])), "Played by Ann");
    assert_eq!(played_by(&names(&["Ann", "Bob"])), "Played by Ann and Bob");
    assert_eq!(
        played_by(&names(&["Ann", "Bob", "Cy"])),
        "Played by Ann, Bob, and Cy"
    );
    assert_eq!(
        played_by(&names(&["Ann", "Bob", "Cy", "Di"])),
        "Played by Ann, Bob, Cy, and 1 other"
    );
    assert_eq!(
        played_by(&names(&["Ann", "Bob", "Cy", "Di", "Ed"])),
        "Played by Ann, Bob, Cy, and 2 others"
    );
}
