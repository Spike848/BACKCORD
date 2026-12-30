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
            through_mic: Vec::new(),
            server: Some("10".into()),
        },
        voice::SoundGroup {
            name: "Default".into(),
            sounds: vec![
                sound("3", "Airhorn", "📯", None),
                sound("4", "Toot", "🎺", None),
            ],
            through_mic: Vec::new(),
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
            through_mic: Vec::new(),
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

/// A sound's file is asked for as its button is pressed, before the click
/// ends and plays it; not by a press on its star, nor where none may play.
#[test]
fn a_sounds_button_has_its_file_as_its_pressed() {
    use backcord_core::chat::Command as Sent;
    use iced::mouse::{self, Button};
    let (mut app, _folder) = soundboard_open();
    super::calls::leave_preview(&mut app);
    assert_eq!(app.call.popup, Some(Popup::Soundboard), "still open");
    // The sounds asked for, and whether to play them.
    let asked = |app: &mut App| -> Vec<(bool, String)> {
        let sent = std::mem::take(&mut app.client.sent).into_iter();
        sent.filter_map(|sent| match sent {
            Sent::Voice(voice::Command::LoadSound(id)) => Some((false, id)),
            Sent::Voice(voice::Command::Soundboard(id)) => Some((true, id)),
            _ => None,
        })
        .collect()
    };
    let pressed = |app: &mut App| {
        app.client.sent.clear();
        interact(app, |ui| {
            let toot = super::last(ui, "Toot");
            ui.point_at(toot);
            ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
                Button::Left,
            ))]);
        });
        asked(app)
    };
    assert_eq!(pressed(&mut app), [(false, "4".to_owned())]);
    app.client.app.state.voice.deafened = true;
    assert!(pressed(&mut app).is_empty(), "deafened, none plays");
    app.client.app.state.voice.deafened = false;
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Toot").expect("the sound");
    });
    let both = [(false, "4".to_owned()), (true, "4".to_owned())];
    assert_eq!(asked(&mut app), both);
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

/// Muted, a sound Soundboard Everywhere plays through the microphone can't
/// be played, so it isn't counted as played either, and the board says
/// why; the others play as ever.
#[test]
fn muted_the_soundboard_says_which_sounds_wait_for_the_microphone() {
    use crate::call::popups::soundboard::first_match;
    const WHY: &str = "Unmute yourself to play the faded sounds.";
    let (mut app, _folder) = soundboard_open();
    let mut groups = app
        .client
        .state()
        .voice
        .soundboard
        .as_deref()
        .unwrap()
        .to_vec();
    groups[0].through_mic = vec!["2".into()];
    let voice = &mut app.client.app.state.voice;
    voice.soundboard = Some(std::sync::Arc::from(groups));
    voice.deafened = false;
    voice.muted = true;
    let plays = |app: &App, name: &str| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click(name).expect("the sound");
        ui.into_messages()
            .any(|message| matches!(message, crate::app::Message::Call(Event::Play(_))))
    };
    assert!(shows(&app, WHY));
    assert!(!plays(&app, "Quack") && plays(&app, "Airhorn"));
    app.call.board_query.reset("quack");
    assert_eq!(first_match(app.ctx()), None, "nor with Enter");
    app.call.board_query.reset("");
    app.client.app.state.voice.muted = false;
    assert!(!shows(&app, WHY));
    assert!(plays(&app, "Quack"));
}

/// The soundboard open on `servers` servers of 40 sounds each, named
/// "Noise {server}-{sound}".
fn many_sounds(servers: usize) -> (App, tempfile::TempDir) {
    let (mut app, folder) = soundboard_open();
    let groups: Vec<voice::SoundGroup> = (0..servers)
        .map(|server| voice::SoundGroup {
            name: format!("Server {server}"),
            sounds: (0..40)
                .map(|sound| voice::SoundChoice {
                    id: format!("{server}-{sound}"),
                    name: format!("Noise {server}-{sound}"),
                    emoji: String::new(),
                    picture: None,
                    favorite: false,
                    guild: Some(server.to_string()),
                    volume: 100,
                    added_by: None,
                })
                .collect(),
            through_mic: Vec::new(),
            server: Some(server.to_string()),
        })
        .collect();
    app.client.app.state.voice.soundboard = Some(std::sync::Arc::from(groups));
    (app, folder)
}

/// The sounds a search lists, group by group, by id.
fn listed(groups: &[crate::call::popups::soundboard::Listed<'_>]) -> Vec<(String, Vec<String>)> {
    groups
        .iter()
        .map(|listed| {
            let ids = listed.sounds.iter().map(|sound| sound.id.clone());
            (listed.group.name.clone(), ids.collect())
        })
        .collect()
}

/// The search's kept words find what folding each sound again finds, and
/// follow the sounds as they change.
#[test]
fn the_soundboards_kept_words_find_the_same_sounds() {
    use crate::call::popups::soundboard::{matching, matching_kept};
    let (app, _folder) = soundboard_open();
    let sounds = app.client.state().voice.soundboard.clone().unwrap();
    let queries = [
        "",
        "creme",
        "brulee",
        "duck",
        "quack",
        "trumpet",
        "postal horn",
        "e",
        "zzz",
        " ",
    ];
    let same = |sounds: &std::sync::Arc<[voice::SoundGroup]>| {
        for query in queries {
            let query = voice::search_fold(query);
            assert_eq!(
                listed(&matching_kept(sounds, &query)),
                listed(&matching(sounds, &query)),
                "{query:?}"
            );
        }
    };
    same(&sounds);
    let mut renamed = sounds.to_vec();
    renamed[0].sounds[1].name = "Zzz".into();
    renamed[1].sounds.remove(0);
    let renamed: std::sync::Arc<[voice::SoundGroup]> = renamed.into();
    same(&renamed);
    assert_eq!(listed(&matching_kept(&renamed, "zzz")).len(), 1);
    same(&sounds);
}

/// What a letter typed costs in the search among 2,000 sounds, for each
/// thing drawn while it stays: every name folded again, as before, and the
/// words kept.
#[test]
#[ignore = "measures the soundboard's search; run it by name with --ignored --nocapture"]
fn soundboard_search_cost() {
    use crate::call::popups::soundboard::{matching, matching_kept};
    let (app, _folder) = many_sounds(50);
    let sounds = app.client.state().voice.soundboard.clone().unwrap();
    let time = |work: &dyn Fn() -> usize| {
        let started = std::time::Instant::now();
        for _ in 0..200 {
            std::hint::black_box(work());
        }
        started.elapsed() / 200
    };
    println!(
        "2,000 sounds searched: before {:?}, after {:?}",
        time(&|| matching(&sounds, "noise 7").len()),
        time(&|| matching_kept(&sounds, "noise 7").len()),
    );
}

/// The "Noise" sounds the window built, in view or not.
fn noises(app: &App) -> std::collections::BTreeSet<String> {
    use super::{Candidate, Settings, Simulator};
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let mut built = std::collections::BTreeSet::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = candidate
            && content.starts_with("Noise ")
        {
            built.insert(content.to_owned());
        }
        None::<()>
    });
    built
}

/// Of thousands of sounds, only those near what's seen are built, wherever
/// the board is scrolled; the arrows reach those that weren't.
#[test]
fn the_soundboard_builds_only_the_sounds_in_view() {
    use iced::keyboard::{self, key};
    let (mut app, _folder) = many_sounds(60);
    let few = |built: &std::collections::BTreeSet<String>| (10..=60).contains(&built.len());
    let built = noises(&app);
    assert!(few(&built), "{} of 2400", built.len());
    assert!(built.contains("Noise 0-0") && shows(&app, "Noise 0-1"));

    let _ = crate::call::update(&mut app, Event::BoardScrolled(20_000.0));
    let built = noises(&app);
    assert!(few(&built), "{} further down", built.len());
    assert!(!built.contains("Noise 0-0"));

    // Scrolled further than a list grown shorter reaches: its end shows.
    let _ = crate::call::update(&mut app, Event::BoardScrolled(1_000_000.0));
    let built = noises(&app);
    assert!(few(&built) && built.contains("Noise 59-39"));
    let alone = app.client.state().voice.soundboard.as_ref().unwrap()[3].clone();
    let alone = crate::call::popups::soundboard::group_key(&alone);
    let _ = crate::call::update(&mut app, Event::BoardGroup(Some(alone)));
    assert!(noises(&app).contains("Noise 3-39"));

    // A sound's menu stays with it, scrolled away.
    let _ = crate::call::update(&mut app, Event::BoardGroup(None));
    let _ = crate::call::update(&mut app, Event::SoundMenu(Some("0-0".into())));
    assert!(noises(&app).contains("Noise 0-0"));
    let _ = crate::call::update(&mut app, Event::SoundMenu(None));

    // Opened again, it's at its top; the arrows then go 100 rows down.
    let _ = crate::call::update(&mut app, Event::Close);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Soundboard));
    assert!(app.call.board_scroll.abs() < f32::EPSILON);
    for _ in 0..100 {
        let _ = app.update(crate::app::Message::Key(
            keyboard::Key::Named(key::Named::ArrowDown),
            keyboard::Modifiers::default(),
        ));
    }
    let chosen = crate::call::popups::soundboard::first_match(app.ctx());
    assert_eq!(chosen.as_deref(), Some("4-38"));
    assert!(app.call.board_scroll > 3000.0, "it follows the arrows");
    let built = noises(&app);
    assert!(few(&built) && built.contains("Noise 4-38"));
}

/// Each line is as tall as its names are drawn, over however many lines of
/// text: one counted shorter would be cut, or lie under the next.
#[test]
fn a_soundboard_line_is_as_tall_as_its_names() {
    use crate::call::popups::soundboard::name_height;
    let (mut app, _folder) = many_sounds(1);
    let names = [
        "Short",
        "A name of several words, over lines",
        "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
        "Crème brûlée à la carte, s'il te",
    ];
    for picture in [false, true] {
        let mut groups = app
            .client
            .state()
            .voice
            .soundboard
            .as_deref()
            .unwrap()
            .to_vec();
        for (sound, name) in groups[0].sounds.iter_mut().zip(names) {
            sound.name = name.into();
            sound.picture = picture.then(|| "https://cdn.test/emoji.png".to_owned());
        }
        app.client.app.state.voice.soundboard = Some(std::sync::Arc::from(groups));
        for name in names {
            let (drawn, counted) = (super::text_height(&app, name), name_height(name, picture));
            assert!(
                (drawn - counted).abs() < 0.1,
                "{name}: {drawn}, not {counted}"
            );
        }
    }
    assert!(name_height(names[2], true) > name_height(names[0], true) * 1.5);
}

/// Another face for the window's text, as a theme, the easy-reading font or
/// Font Loader brings, wraps names elsewhere: their heights follow it. Every
/// test thread shares the font system, so this one changes the face in a
/// process of its own.
#[test]
fn a_soundboards_names_are_measured_again_in_another_face() {
    use crate::{
        call::popups::soundboard::name_height,
        fonts::{self, UiFace},
    };
    const ALONE: &str = "BACKCORD_TEST_FACE_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let (_, module) = module_path!().split_once("::").expect("the crate's name");
        let run = std::process::Command::new(std::env::current_exe().expect("this program"))
            .arg(format!(
                "{module}::a_soundboards_names_are_measured_again_in_another_face"
            ))
            .args(["--exact", "--nocapture"])
            .env(ALONE, "1")
            .output()
            .expect("the test alone");
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(
            run.status.success() && said.contains("1 passed"),
            "{said}{}",
            String::from_utf8_lossy(&run.stderr)
        );
        return;
    }
    let (mut app, _folder) = many_sounds(1);
    // Of many lengths, so that some wrap in one face and not in the other;
    // no more than the board builds at its top.
    let names: Vec<String> = (5..=28).map(|letters| "e".repeat(letters)).collect();
    let mut groups = app
        .client
        .state()
        .voice
        .soundboard
        .as_deref()
        .unwrap()
        .to_vec();
    for (sound, name) in groups[0].sounds.iter_mut().zip(&names) {
        sound.name.clone_from(name);
    }
    app.client.app.state.voice.soundboard = Some(std::sync::Arc::from(groups));
    let heights = || -> Vec<f32> {
        names
            .iter()
            .map(|name| {
                let (drawn, counted) = (super::text_height(&app, name), name_height(name, false));
                assert!(
                    (drawn - counted).abs() < 0.1,
                    "{name}: {drawn}, not {counted}"
                );
                counted
            })
            .collect()
    };
    let before = heights();
    fonts::choose_face(UiFace::Pixel);
    assert_ne!(heights(), before, "some wrap elsewhere");
    fonts::choose_face(UiFace::DmSans);
    assert_eq!(heights(), before, "and back");
}
