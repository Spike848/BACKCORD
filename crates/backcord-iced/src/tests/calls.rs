//! The call: the dock's noise toggle, the device menus' volumes and a
//! device gone away, the share menu in a short window, the microphone's
//! level only while its menu shows, the dock's channel line, a voice
//! channel's Join, someone's volumes and menu from their tile, a camera's
//! tile before its first frame, the call's own order under its channel,
//! and the dock's share button stopping a stream at a press.

use backcord_core::{
    application::{Action, Navigation},
    noise::Suppressor,
    stream_worker::{Shareable, Source},
    voice,
};
use iced::{Point, Rectangle, Size};

use super::{centred_in_button, change, interact, last, preview, shows};
use crate::{
    app::App,
    call::{Event, Popup},
};

/// In the preview's call in Lounge, its channel open: a click on it joins,
/// as Discord's does, and a second shows it.
fn in_call() -> (App, tempfile::TempDir, String) {
    let (mut app, folder) = preview();
    let room = "lounge".to_owned();
    app.client.dispatch(Action::SelectRoom(room.clone()));
    let _ = app.sync();
    assert!(app.client.state().voice.active(), "the preview joins");
    assert_ne!(app.client.state().selected.as_deref(), Some("lounge"));
    app.client.dispatch(Action::SelectRoom(room.clone()));
    let _ = app.sync();
    (app, folder, room)
}

/// Navigate to Current Call shows the call from another channel, as the
/// window's Ctrl+Shift+Alt+V does; out of a call it does nothing.
#[test]
fn navigate_to_current_call_shows_the_call() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, room) = in_call();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    let count = app.keybinds.count;
    let _ = app.update(crate::app::Message::Keybinds(
        count,
        Told::Toggled(Bind::NavigateToCall),
    ));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
}

/// The voice commands the core sent since last asked, by name.
fn told_the_call(app: &mut App) -> Vec<&'static str> {
    use backcord_core::chat::Command as Sent;
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Sent::Voice(voice::Command::Join(_)) => Some("join"),
            Sent::Voice(voice::Command::Mute(true)) => Some("mute"),
            Sent::Voice(voice::Command::Mute(false)) => Some("unmute"),
            Sent::Voice(voice::Command::Deafen(true)) => Some("deafen"),
            Sent::Voice(voice::Command::Deafen(false)) => Some("undeafen"),
            Sent::Voice(voice::Command::DeafenUnmuted) => Some("deafen unmuted"),
            _ => None,
        })
        .collect()
}

/// Lounge in a Discord server this account ("1") may join.
fn lounge_to_join() -> (App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::permission;
    super::server::discord_server(permission::CONNECT | permission::SPEAK, |_, _| {})
}

/// The call in Lounge as the voice thread says it is: muted, deafened, and
/// whether undeafening unmutes.
fn lounge_says(app: &mut App, muted: bool, deafened: bool, unmutes: bool) {
    change(app, |state| {
        state.voice.phase = voice::Phase::Connected;
        state.voice.room = Some("discord:10:14".into());
        state.voice.muted = muted;
        state.voice.deafened = deafened;
        state.voice.unmute_on_undeafen = unmutes;
    });
}

/// What the file holds after a call in Lounge left open, its last word
/// `says`: BACKCORD is killed, nothing put away.
fn killed_in_lounge(says: (bool, bool, bool)) -> crate::layout::Layout {
    let (mut app, folder) = lounge_to_join();
    // Joined muted, as every join is, then as the person has it.
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    lounge_says(&mut app, says.0, says.1, says.2);
    crate::layout::flush(folder.path());
    crate::layout::Layout::read(folder.path())
}

/// Rejoin Voice joins again as the person was, by what the file kept: muted,
/// the call is never told to open the microphone, which nothing else does;
/// deafened, it's deafened; from a file that doesn't say, it's muted.
#[test]
fn a_restart_joins_again_muted_and_deafened_as_it_was() {
    for (says, silenced, told) in [
        (Some((true, false, false)), (true, false), vec![]),
        (Some((true, true, false)), (true, true), vec!["deafen"]),
        (
            Some((true, true, true)),
            (true, true),
            vec!["deafen unmuted"],
        ),
        (Some((false, false, false)), (false, false), vec!["unmute"]),
        // An older version's file.
        (None, (true, false), vec![]),
    ] {
        let mut kept = killed_in_lounge(says.unwrap_or((false, false, false)));
        assert!(kept.last_voice.is_some());
        if says.is_none() {
            kept.hushed.clear();
        }
        let (mut app, _folder) = lounge_to_join();
        app.layout.hushed = kept.hushed;
        if says.is_some() {
            assert_eq!(crate::account::silenced(&app), silenced, "before any call");
        }
        app.client.sent.clear();
        app.layout.last_voice = kept.last_voice;
        let _ = app.sync();
        assert_eq!(told_the_call(&mut app), ["join"], "{says:?}");
        assert_eq!(crate::account::silenced(&app), silenced, "as it connects");
        lounge_says(&mut app, true, false, false);
        assert_eq!(told_the_call(&mut app), told, "{says:?}");
    }
}

/// What the file holds once the graphics card was lost for good in a call in
/// Lounge, muted and deafened.
fn card_lost_in_lounge() -> crate::layout::Layout {
    let (mut app, folder) = lounge_to_join();
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, true, true, false);
    crate::sync::keep_lost_call(folder.path());
    crate::layout::flush(folder.path());
    crate::layout::Layout::read(folder.path())
}

/// A graphics card lost for good starts BACKCORD again on its own: the call
/// comes back as it was even with Rejoin Voice off, and Instant Screenshare
/// shares nothing in it. Any other restart, or one long after, leaves it.
#[test]
fn a_call_lost_with_the_graphics_card_comes_back_without_sharing() {
    use backcord_core::chat::Command as Sent;
    let kept = card_lost_in_lounge();
    let lost = kept.lost_call.clone().expect("the call is kept");
    assert_eq!((&*lost.user, &*lost.room), ("1", "discord:10:14"));
    let start = |lost| {
        let (mut app, folder) = lounge_to_join();
        app.layout.prefs.rejoin_voice = Some(false);
        app.layout.prefs.instant_screenshare = Some(true);
        app.layout.hushed.clone_from(&kept.hushed);
        app.layout.last_voice.clone_from(&kept.last_voice);
        app.layout.lost_call = lost;
        app.client.sent.clear();
        let _ = app.sync();
        (app, folder)
    };
    let (mut app, _folder) = start(Some(lost.clone()));
    assert_eq!(told_the_call(&mut app), ["join"]);
    assert_eq!(crate::account::silenced(&app), (true, true));
    lounge_says(&mut app, true, false, false);
    assert!(
        !app.client.sent.iter().any(|sent| matches!(
            sent,
            Sent::Voice(voice::Command::GoLive(..) | voice::Command::Video(true))
        )),
        "nothing shared or filmed"
    );
    assert_eq!(told_the_call(&mut app), ["deafen"]);

    let (mut app, _folder) = start(None);
    assert!(told_the_call(&mut app).is_empty(), "Rejoin Voice is off");
    let (mut app, _folder) = start(Some(crate::layout::LostCall { at: 1, ..lost }));
    assert!(told_the_call(&mut app).is_empty(), "long ago");
}

/// A DM's call comes back only while someone else is still in it, as an
/// empty one would ring them, and not while it rings here.
#[test]
fn a_dm_call_lost_with_the_graphics_card_comes_back_to_who_is_there() {
    let lost = card_lost_in_lounge().lost_call;
    // Lounge as a DM, with those by these ids in its call.
    let dm = |app: &mut App, people: &[&str], incoming: bool| {
        change(app, |state| {
            let room = state
                .rooms
                .iter_mut()
                .find(|room| room.id == "discord:10:14")
                .map(std::sync::Arc::make_mut)
                .expect("Lounge");
            (room.voice, room.direct, room.incoming) = (false, true, incoming);
            room.capabilities.dm_calls = true;
            room.people = people
                .iter()
                .map(|id| backcord_core::chat::VoicePerson {
                    id: format!("discord:{id}"),
                    ..Default::default()
                })
                .collect();
        });
    };
    let (mut app, _folder) = lounge_to_join();
    app.layout.lost_call.clone_from(&lost);
    app.client.sent.clear();
    dm(&mut app, &[], false);
    dm(&mut app, &["1"], false);
    assert!(told_the_call(&mut app).is_empty(), "nobody else there");
    dm(&mut app, &["1", "2"], false);
    assert_eq!(told_the_call(&mut app), ["join"]);

    let (mut app, _folder) = lounge_to_join();
    app.layout.lost_call = lost;
    app.client.sent.clear();
    dm(&mut app, &["2"], true);
    dm(&mut app, &["2"], false);
    assert!(
        told_the_call(&mut app).is_empty(),
        "it rang: theirs to answer"
    );
}

/// Muted in a call, the next one starts muted too, whoever starts it, until
/// the account's microphone is turned on; another account's isn't muted by
/// it, nor is its own mute undone by the other.
#[test]
fn a_mute_outlives_its_call_and_is_its_accounts_own() {
    let (mut app, _folder) = lounge_to_join();
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    lounge_says(&mut app, true, false, false);
    // Over, the call says muted and hearing whatever it was.
    change(&mut app, |state| state.voice = voice::State::default());
    assert_eq!(crate::account::silenced(&app), (true, false));
    app.client.sent.clear();
    lounge_says(&mut app, true, false, false);
    assert!(told_the_call(&mut app).is_empty(), "no microphone");
    change(&mut app, |state| state.voice = voice::State::default());

    app.client.app.state.discord_user = Some("2".into());
    assert_eq!(crate::account::silenced(&app), (false, false));
    crate::call::toggle_on_join(&mut app, false);
    crate::call::toggle_on_join(&mut app, false);
    assert_eq!(crate::account::silenced(&app), (false, false));
    app.client.app.state.discord_user = Some("1".into());
    assert_eq!(crate::account::silenced(&app), (true, false), "its own");
    crate::call::toggle_on_join(&mut app, false);
    assert_eq!(crate::account::silenced(&app), (false, false));
}

/// Muted and deafened from the card, then speaking and hearing in the call:
/// the next one starts as that one was left, not as the card had it before.
#[test]
fn how_a_call_was_left_outlives_what_the_card_said_before_it() {
    let (mut app, _folder) = lounge_to_join();
    crate::call::toggle_on_join(&mut app, false);
    crate::call::toggle_on_join(&mut app, true);
    assert_eq!(crate::account::silenced(&app), (true, true));
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, true, true, false);
    lounge_says(&mut app, false, false, false);
    change(&mut app, |state| state.voice = voice::State::default());
    assert_eq!(crate::account::silenced(&app), (false, false));
}

/// Rejoined from a file that doesn't say how the account was left, a call is
/// muted, and deafened too when the card said so.
#[test]
fn an_older_files_deafening_counts_as_it_joins_again() {
    let kept = killed_in_lounge((false, false, false));
    let (mut app, _folder) = lounge_to_join();
    app.layout.hushed.clear();
    app.layout.deafen_on_join = true;
    app.layout.last_voice = kept.last_voice;
    app.client.sent.clear();
    let _ = app.sync();
    assert_eq!(told_the_call(&mut app), ["join"]);
    assert_eq!(crate::account::silenced(&app), (true, true));
    lounge_says(&mut app, true, false, false);
    assert_eq!(told_the_call(&mut app), ["deafen"]);
}

/// A mic test deafens the call while it runs: left or killed meanwhile, the
/// next one doesn't start deafened. What's done once it's over is kept.
#[test]
fn a_mic_tests_deafening_isnt_kept() {
    let left = |app: &App| app.layout.joins(Some("1"));
    let (mut app, _folder) = lounge_to_join();
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    let _ = crate::call::update(&mut app, Event::MicTest);
    assert_eq!(told_the_call(&mut app).last(), Some(&"deafen"));
    lounge_says(&mut app, true, true, true);
    assert_eq!(left(&app), (true, false));
    // Over, the call says so a moment later.
    let _ = crate::call::update(&mut app, Event::MicTest);
    assert_eq!(told_the_call(&mut app), ["undeafen"]);
    let _ = app.sync();
    assert_eq!(left(&app), (true, false));
    lounge_says(&mut app, false, false, false);
    lounge_says(&mut app, true, true, true);
    assert_eq!(left(&app), (true, true), "deafened by hand");
    lounge_says(&mut app, false, false, false);
    let _ = crate::call::update(&mut app, Event::MicTest);
    lounge_says(&mut app, true, true, true);
    change(&mut app, |state| state.voice = voice::State::default());
    assert_eq!(crate::account::silenced(&app), (false, false));
}

/// Muted in the main window with a chat window open, a call in that one
/// opened the microphone; and what was muted there was forgotten.
#[test]
fn a_mute_is_kept_across_the_chat_windows() {
    use crate::{app::Message, chatwin};
    let (mut main, folder) = lounge_to_join();
    main.layout.prefs.chatwin = Some(true);
    let room = "discord:10:11".to_owned();
    let _ = main.update(Message::ChatWin(chatwin::Event::Open(room.clone())));
    chatwin::TOLD.with_borrow_mut(Vec::clear);
    crate::call::toggle_on_join(&mut main, false);
    let _ = main.update(Message::Nothing);
    let _ = main.update(Message::Nothing);
    let mut told = chatwin::TOLD.take();
    told.retain(|line| line.starts_with("hushed "));
    assert_eq!(
        told,
        [r#"hushed ["1",{"muted":true,"deafened":false}]"#],
        "once"
    );

    let (mut chat, _folder) = lounge_to_join();
    chatwin::set_child(Some(&room));
    let muted = crate::layout::Hushed {
        muted: true,
        deafened: false,
    };
    let told = chatwin::Event::Hushed("1".into(), muted);
    let _ = chat.update(Message::ChatWin(told));
    chat.client.sent.clear();
    lounge_says(&mut chat, true, false, false);
    assert!(told_the_call(&mut chat).is_empty(), "no microphone");
    lounge_says(&mut chat, false, false, false);
    lounge_says(&mut chat, true, true, true);
    chatwin::set_child(None);

    assert_eq!(crate::account::silenced(&main), (true, false));
    chatwin::hear_asked();
    let _ = main.sync();
    assert_eq!(crate::account::silenced(&main), (true, true));
    assert_eq!(main.layout.joins(Some("1")), (true, true));
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.joins(Some("1")), (true, true), "for the next start");
}

/// Muted by its keys in a chat window while the main window was in the call,
/// the microphone stayed open there; and with that window at rest it wasn't
/// kept until its next change, so a kill before it forgot it.
#[test]
fn a_mute_in_a_chat_window_mutes_the_call_in_the_main_one() {
    use crate::{app::Message, chatwin};
    let hushed = |muted, deafened| crate::layout::Hushed { muted, deafened };
    let (mut main, folder) = lounge_to_join();
    lounge_says(&mut main, true, false, false);
    lounge_says(&mut main, false, false, false);
    main.client.sent.clear();
    for (left, told, says) in [
        (hushed(true, false), &["mute"][..], (true, false, false)),
        (hushed(false, false), &["unmute"], (false, false, false)),
        (hushed(false, true), &["deafen"], (true, true, true)),
        // Undeafened alone, the call would open the microphone again.
        (
            hushed(true, false),
            &["mute", "undeafen"],
            (true, false, false),
        ),
        (hushed(true, true), &["deafen"], (true, true, false)),
        (hushed(false, false), &["unmute"], (false, false, false)),
    ] {
        chatwin::set_child(Some("discord:10:11"));
        chatwin::hand_hushed("1".into(), left);
        chatwin::set_child(None);
        chatwin::hear_asked();
        assert!(chatwin::said_left(), "the window at rest is woken");
        let _ = main.update(Message::ChatWin(chatwin::Event::SaidLeft));
        assert_eq!(told_the_call(&mut main), told);
        crate::layout::flush(folder.path());
        let kept = crate::layout::Layout::read(folder.path());
        assert_eq!(kept.hushed.get("1"), Some(&left), "for the next start");
        lounge_says(&mut main, says.0, says.1, says.2);
        assert!(told_the_call(&mut main).is_empty(), "once");
    }
    // Another account's, and what it is already, leave the call alone.
    chatwin::set_child(Some("discord:10:11"));
    chatwin::hand_hushed("2".into(), hushed(true, false));
    chatwin::hand_hushed("1".into(), hushed(false, false));
    chatwin::set_child(None);
    chatwin::hear_asked();
    let _ = main.sync();
    assert!(told_the_call(&mut main).is_empty());
    // A mic test deafened the call, which goes on until it ends: muted
    // meanwhile, the call stays muted after it.
    lounge_says(&mut main, true, true, true);
    main.call.tested = true;
    chatwin::set_child(Some("discord:10:11"));
    chatwin::hand_hushed("1".into(), hushed(true, false));
    chatwin::set_child(None);
    chatwin::hear_asked();
    chatwin::take_hushed(&mut main);
    assert_eq!(told_the_call(&mut main), ["mute"]);
}

/// With no Discord account linked, a Matrix call's mute is kept as well, by
/// the Matrix account.
#[test]
fn a_matrix_calls_mute_outlives_it_too() {
    let (mut app, _folder) = lounge_to_join();
    app.client.app.state.discord_user = None;
    app.client.app.state.account = Some("@me:test".into());
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    lounge_says(&mut app, true, false, false);
    change(&mut app, |state| state.voice = voice::State::default());
    assert_eq!(crate::account::silenced(&app), (true, false));
    crate::call::toggle_on_join(&mut app, false);
    assert_eq!(app.layout.joins(Some("@me:test")), (true, false));
}

/// Whatever restarts BACKCORD says so when that ends a call, as the updater
/// does: Safe Mode's button, its banner's and the command palette's.
#[test]
fn what_restarts_says_it_leaves_the_call() {
    use crate::settings::{Event as Settings, Section};
    let offers = |app: &App, name: &str| {
        crate::palette::commands(app)
            .iter()
            .any(|command| command.found.name == name)
    };
    let (mut app, _folder, _) = in_call();
    assert!(offers(&app, "Leave the call and restart"));
    assert!(!offers(&app, "Restart BACKCORD"));
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(crate::app::Message::Settings(Settings::Open(
        Section::Extras,
    )));
    assert!(shows(&app, "Leave the call and restart in Safe Mode"));
    assert!(
        shows(&app, "Find the culprit"),
        "which restarts nothing yet"
    );
    let _ = app.update(crate::app::Message::Settings(Settings::Close));
    app.sysplus.safe = true;
    assert!(shows(&app, "Leave the call and exit Safe Mode"));
    assert!(shows(&app, "Leave the call and find the culprit"));
    let _ = crate::call::update(&mut app, Event::Leave);
    let _ = app.sync();
    assert!(shows(&app, "Exit Safe Mode"));
    assert!(offers(&app, "Restart BACKCORD"));
}

/// The voice and video keybinds act on the call this account is in, as
/// Discord's: the camera, the soundboard (held, or pressed again), the
/// voice channel's chat, Go Live's window and leaving; out of a call they
/// do nothing.
#[test]
fn the_call_keybinds_act_on_the_call_and_do_nothing_out_of_one() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, room) = in_call();
    let told = |app: &mut App, told: Told| {
        let count = app.keybinds.count;
        let _ = app.update(crate::app::Message::Keybinds(count, told));
    };
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, None, "pressed again, it closes");
    told(&mut app, Told::Toggled(Bind::SoundboardHold));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    told(&mut app, Told::Released(Bind::SoundboardHold));
    assert_eq!(app.call.popup, None, "let go, it closes");
    let camera = app.client.state().voice.camera_phase;
    told(&mut app, Told::Toggled(Bind::ToggleCamera));
    assert!(app.call.camera_preview.is_some(), "it asks first");
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    assert_ne!(app.client.state().voice.camera_phase, camera);
    told(&mut app, Told::Toggled(Bind::ToggleCamera));
    assert!(app.call.camera_preview.is_none(), "turning it off doesn't");
    // A preview voice room has no chat; a Discord voice channel's has.
    let lounge = app
        .client
        .app
        .state
        .rooms
        .iter_mut()
        .find(|found| found.id == room);
    std::sync::Arc::make_mut(lounge.unwrap()).network = backcord_core::network::Network::Discord;
    let chat = app.client.state().voice_chat;
    told(&mut app, Told::Toggled(Bind::ToggleVoiceChannelChat));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert_ne!(app.client.state().voice_chat, chat);
    told(&mut app, Told::Toggled(Bind::ToggleVoiceChannelChat));
    assert_eq!(app.client.state().voice_chat, chat);
    // Nothing shared yet: Go Live's window is listed to open.
    told(&mut app, Told::Toggled(Bind::ToggleGoLive));
    assert!(app.call.share_listing.is_some());
    told(&mut app, Told::Toggled(Bind::DisconnectVoice));
    assert!(!app.client.state().voice.active(), "it left");
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, None, "out of a call, nothing");
}

/// Discord's client keeps the user's own mute apart from deafening: a
/// call joined deafened undeafens to the microphone its other preference
/// asks for, and deafening in a call leaves the mute as it was.
#[test]
fn undeafening_leaves_the_mute_as_it_was() {
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    let deafen = |app: &mut App| {
        let _ = app.update(crate::app::Message::Account(crate::account::Event::Deafen));
        let _ = app.sync();
    };
    for unmute in [true, false] {
        let (mut app, _folder) = preview();
        app.layout.deafen_on_join = true;
        app.layout.unmute_on_join = Some(unmute);
        app.client
            .dispatch(Action::Voice(voice::Command::Join("lounge".into())));
        // Once for the join, which deafens, and once for the deafening.
        let _ = app.sync();
        let _ = app.sync();
        assert_eq!(call(&app), (true, true), "joined deafened, and so muted");
        deafen(&mut app);
        assert_eq!(call(&app), (!unmute, false));
        deafen(&mut app);
        assert_eq!(call(&app), (true, true));
        deafen(&mut app);
        assert_eq!(call(&app), (!unmute, false), "and so each time");
    }
}

#[test]
fn the_docks_noise_toggle_turns_back_on_the_kind_last_used() {
    let (mut app, folder) = preview();
    let stored = || {
        crate::layout::Layout::read(folder.path())
            .voice
            .noise_suppression
    };
    // DeepFilterNet, as it comes, goes off and comes back.
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::Off);
    assert_eq!(stored(), Suppressor::Off, "saved");
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(
        app.layout.voice.noise_suppression,
        Suppressor::DeepFilterNet
    );
    // RNNoise, picked in the input menu, is the one it brings back.
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::RNNoise));
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::Off);
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    assert_eq!(stored(), Suppressor::RNNoise);
    // Off picked there after RNNoise brings RNNoise back too.
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::Off));
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::DeepFilterNet));
}

#[test]
fn a_chosen_device_that_went_away_shows_as_not_connected() {
    use crate::call::device_rows;
    let device = |id: &str, name: &str| voice::Device {
        id: id.into(),
        name: name.into(),
    };
    let both = [
        device("{speakers}", "Speakers"),
        device("{headphones}", "Headphones"),
    ];
    let (rows, index) = device_rows(&both, Some("{headphones}"));
    assert_eq!(rows, ["Speakers", "Headphones"]);
    assert_eq!(index, Some(1));
    // A device known by its name, as on PulseAudio, has it in its id.
    let (rows, index) = device_rows(&both[..1], Some("name:USB headset"));
    assert_eq!(rows, ["Speakers", "USB headset (not connected)"]);
    assert_eq!(index, Some(1));
    // The default entry's id names the default it had; it stays the default.
    let pulse = [
        device("name:default: Headset", "default: Headset"),
        device("name:Headset", "Headset"),
    ];
    let (rows, index) = device_rows(&pulse, Some("name:default: Built-in"));
    assert_eq!(rows, ["Default (Headset)", "Headset"]);
    assert_eq!(index, Some(0));
    assert_eq!(device_rows(&[], None), (vec![], None), "nothing to choose");
    assert_eq!(device_rows(&both, None).1, Some(0), "the default, first");
}

#[test]
fn call_volumes_play_while_dragged_and_are_remembered() {
    let (mut app, folder) = preview();
    // Other tests' windows play their volumes as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, false));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, false));
    assert!((backcord_core::volume::microphone() - 1.995).abs() < 1e-3);
    assert!((backcord_core::volume::speakers() - 0.143).abs() < 1e-3);
    assert_eq!(
        stored().microphone_volume,
        None,
        "a drag's steps aren't saved"
    );
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, true));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, true));
    assert_eq!(stored().microphone_volume, Some(200));
    assert_eq!(stored().speaker_volume, Some(50));
    // Both go past Discord's 200% to 400%, typed or dragged, and no
    // further.
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 999, true));
    assert_eq!(stored().microphone_volume, Some(400));
    assert!((backcord_core::volume::microphone() - 3.991).abs() < 1e-3);
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 300, true));
    assert_eq!(stored().speaker_volume, Some(300));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 999, true));
    assert_eq!(stored().speaker_volume, Some(400));
    assert!((backcord_core::volume::speakers() - 3.991).abs() < 1e-3);
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, true));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, true));
    // A new window plays at the volumes kept, and the defaults at none.
    crate::layout::Voice::default().play_volumes();
    assert_eq!(backcord_core::volume::microphone(), 1.0);
    stored().play_volumes();
    assert!((backcord_core::volume::speakers() - 0.143).abs() < 1e-3);
    crate::layout::Voice::default().play_volumes();
}

/// The camera button opens its menu, as the share button does: the
/// quality chosen there is the call's, and turning the camera on closes it.
#[test]
fn the_camera_button_opens_its_quality_and_turns_it_on() {
    use backcord_core::voice::{CameraQuality, Resolution};
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Camera));
    assert_eq!(app.call.popup, Some(Popup::Camera));
    let chosen = CameraQuality {
        resolution: Resolution::P1080,
        fps: 60,
    };
    let _ = crate::call::update(&mut app, Event::CameraQuality(chosen));
    let _ = app.sync();
    assert_eq!(app.client.state().voice.camera_quality, chosen);
    assert_eq!(
        app.call.popup,
        Some(Popup::Camera),
        "a choice keeps it open"
    );
    let _ = crate::call::update(&mut app, Event::Camera);
    assert_eq!(app.call.popup, None);
    // "Ready to video chat?" first.
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    let _ = app.sync();
    assert_ne!(
        app.client.state().voice.camera_phase,
        voice::CameraPhase::Off
    );
    // Its menu goes with the call.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Camera));
    super::change(&mut app, |state| {
        state.voice.phase = voice::Phase::Disconnected;
    });
    assert_eq!(app.call.popup, None);
}

/// What a listing of the screens and windows says, as it comes.
fn listed(count: u64) -> Event {
    use crate::call::{Listing, ShareEvent};
    let listed = vec![Shareable {
        source: Source::Display(1),
        title: "Entire screen".into(),
    }];
    Event::Share(ShareEvent::Listed(
        count,
        std::sync::Arc::new(Listing(listed)),
    ))
}

#[test]
fn the_share_menu_waits_for_its_own_listing_and_a_cancel_drops_it() {
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    // Escape while it's listed cancels it: what's listed after opens nothing.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let first = app.call.share_listing.expect("listing");
    let _ = app.update(crate::app::Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert_eq!(app.call.share_listing, None, "Escape cancels it");
    let _ = crate::call::update(&mut app, listed(first));
    assert_eq!(app.call.popup, None, "nothing opens after the cancel");
    // A second click on Go Live cancels it too, and a third lists anew,
    // which the first listing's late answer doesn't open.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    assert_eq!(app.call.share_listing, None);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let third = app.call.share_listing.expect("listing again");
    let _ = crate::call::update(&mut app, listed(first));
    assert_eq!(app.call.popup, None, "an older listing's answer");
    // The input menu opened meanwhile stays.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    let _ = crate::call::update(&mut app, listed(third));
    assert_eq!(app.call.popup, Some(Popup::Input));
    // Out of the call, its listing opens nothing.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let fourth = app.call.share_listing.expect("listing");
    app.client
        .dispatch(Action::Voice(backcord_core::voice::Command::Leave));
    let _ = app.sync();
    let _ = crate::call::update(&mut app, listed(fourth));
    assert_eq!(app.call.popup, None, "left the call meanwhile");
    // Its own answer, in the call, opens it.
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    assert_eq!(app.call.popup, Some(Popup::Share));
}

#[test]
fn the_share_menu_fits_a_short_window_and_keeps_its_button() {
    use crate::call::{Listing, ShareEvent};
    let (mut app, _folder, _) = in_call();
    app.shell.frame = Size::new(800.0, 560.0);
    crate::window_bar::fit_window(&mut app);
    // More than the window is tall: a screen, twelve windows, four cameras.
    let mut listed = vec![Shareable {
        source: Source::Display(1),
        title: "Entire screen".into(),
    }];
    listed.extend((0..12).map(|index| Shareable {
        source: Source::Window(index),
        title: format!("Window {index}"),
    }));
    listed.extend((0..4).map(|index| Shareable {
        source: Source::Camera(format!("camera{index}")),
        title: format!("Camera {index}"),
    }));
    // Opened from the share button near the window's foot.
    app.call.spot.set(Rectangle::new(
        Point::new(500.0, 500.0),
        Size::new(52.0, 52.0),
    ));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::Listed(
            count,
            std::sync::Arc::new(Listing(listed)),
        )),
    );
    assert_eq!(app.call.popup, Some(Popup::Share));
    let mut go = None;
    interact(&mut app, |ui| {
        let at = last(ui, "Go Live");
        go = Some(at);
        assert!(at.y < 560.0 - 8.0, "Go Live is in view, at {at:?}");
        assert!(ui.find("Entire Screen").is_ok(), "the screens' tab");
        ui.click("Window 1").expect("a window to pick");
    });
    assert_eq!(app.call.share.as_ref().map(|share| share.pick), Some(2));
    // The foot's buttons hold their faces in their middles.
    centred_in_button(&app, "Sound on", false);
    centred_in_button(&app, "Go Live", false);
}

#[test]
fn the_input_menu_measures_the_microphone_only_while_it_shows() {
    let (mut app, _folder) = preview();
    assert!(!crate::call::metering(&app));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    assert!(crate::call::metering(&app), "the level shows");
    assert!(shows(&app, "INPUT LEVEL"));
    assert!(shows(&app, "Input Device"));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(!crate::call::metering(&app));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Output));
    assert!(
        !crate::call::metering(&app),
        "the speakers' menu has no level"
    );
    assert!(shows(&app, "Output Volume"));
}

#[test]
fn clicking_the_docks_channel_line_opens_the_call() {
    let (mut app, _folder, room) = in_call();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert!(shows(&app, "Preview voice"));
    interact(&mut app, |ui| {
        let line = super::starting(ui, "Lounge").expect("the dock's line");
        ui.point_at(line);
        ui.simulate(iced_test::simulator::click());
    });
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
}

#[test]
fn a_voice_channel_this_account_isnt_in_offers_to_join() {
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Leave);
    let _ = app.sync();
    assert!(!app.client.state().voice.active());
    assert!(shows(&app, "Join voice"));
    let description = crate::call::stage::voice_description(&app);
    assert!(description.contains("Join and hang out."), "{description}");
    assert!(shows(&app, &description));
}

/// A channel offered to join shows who is in it, counting those whose faces
/// don't fit, and says when it's full.
#[test]
fn a_voice_channels_join_shows_who_is_there_and_when_its_full() {
    let (mut app, _folder, room) = in_call();
    let _ = crate::call::update(&mut app, Event::Leave);
    let fill = |app: &mut App, count: usize| {
        change(app, |state| {
            let lounge = state.rooms.iter_mut().find(|found| found.id == room);
            let lounge = std::sync::Arc::make_mut(lounge.expect("the Lounge"));
            lounge.voice_limit = 20;
            lounge.people = (0..count)
                .map(|at| backcord_core::chat::VoicePerson {
                    id: at.to_string(),
                    name: format!("Person {at}"),
                    ..Default::default()
                })
                .collect();
        });
    };
    fill(&mut app, 3);
    assert!(shows(&app, "Join voice"));
    assert!(!shows(&app, "This voice channel is full."));
    fill(&mut app, 20);
    assert!(shows(&app, "+13"), "seven faces, and the others counted");
    assert!(shows(&app, "This voice channel is full."));
}

/// A DM's call ringing while Settings covers the window shows over it, also
/// the open DM's, whose own panel is under it; it's answered with the
/// camera too.
#[test]
fn a_call_ringing_shows_over_settings() {
    use crate::app::Message;
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::Open("riley".into()));
    let _ = app.sync();
    change(&mut app, |state| {
        let riley = state.rooms.iter_mut().find(|room| room.id == "riley");
        let riley = std::sync::Arc::make_mut(riley.expect("Riley's DM"));
        riley.capabilities.dm_calls = true;
        riley.incoming = true;
    });
    assert!(crate::call::dm::incoming_view(&app).is_none(), "its panel");
    assert!(shows(&app, "Accept"));
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Appearance,
    )));
    assert!(crate::call::dm::incoming_view(&app).is_some());
    for label in ["Incoming call", "Decline", "Accept", "Video"] {
        assert!(shows(&app, label), "{label}");
    }
    // Offline it can't be answered, nor known to ring still.
    change(&mut app, |state| {
        state.preview = false;
        state.discord_online = false;
    });
    assert!(crate::call::ringing(app.client.state()).next().is_none());
}

/// While the call's connection comes back, the line over its stage says so
/// and its people stay, rather than say this account is alone.
#[test]
fn a_call_coming_back_says_so_over_its_stage() {
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        state.voice.participants.truncate(1);
        state.voice.phase = voice::Phase::Reconnecting;
    });
    let line = crate::call::stage::voice_description(&app);
    assert_eq!(line, "Reconnecting voice...");
    assert!(shows(&app, &line));
    change(&mut app, |state| {
        state.voice.phase = voice::Phase::Connected;
    });
    assert!(crate::call::stage::voice_description(&app).starts_with("You're here alone."));
}

/// With several streams watched, the bar's "..." opens the menu of the one
/// shown large, not the first watched.
#[test]
fn the_bars_stream_menu_is_of_the_stream_shown_large() {
    use crate::app::Message;
    use crate::call::stage::{Slot, on_stage, stage};
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.user = id.into();
            other.local = false;
            other.streaming = true;
            state.voice.participants.push(other);
            state.voice.watching.push(voice::Watching {
                user: id.into(),
                name: id.into(),
                opening: false,
                frames: None,
                viewers: Vec::new(),
                quality: None,
                paused: false,
            });
        }
    });
    let place = stage(&app).0.iter().position(|slot| match slot {
        Slot::Stream(index) => on_stage(&app.client.state().voice)[*index].id == "carl",
        _ => false,
    });
    let _ = app.update(Message::Call(Event::Focus(place)));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    let frame = app.shell.frame;
    let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
    let mut x = 4.0;
    while x < frame.width {
        ui.point_at(Point::new(x, frame.height - 16.0 - 26.0));
        let _ = ui.simulate(iced_test::simulator::click());
        x += 12.0;
    }
    let menus: Vec<String> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::Call(Event::StreamMenu(user)) => Some(user),
            _ => None,
        })
        .collect();
    assert!(!menus.is_empty(), "the bar has the stream's menu");
    assert!(menus.iter().all(|user| user == "carl"), "{menus:?}");
}

/// The stream ending while its Switch window is open: what's picked then
/// goes live anew, rather than switch a stream that isn't there.
#[test]
fn a_stream_ended_while_switching_goes_live_anew() {
    use crate::call::ShareEvent;
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    app.call.share.as_mut().expect("the window").switching = true;
    app.call.shared_before = false;
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Go));
    assert!(app.call.shared_before, "it went live");
    assert!(app.call.share.is_none());
}

#[test]
fn someones_tile_right_clicked_sets_their_volume_and_keeps_it() {
    let (mut app, folder, room) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    // One's own tile has only the call grid's choices in the preview.
    let you = app.client.state().voice.participants[0].person.clone();
    let _ = crate::call::update(
        &mut app,
        Event::Person(room.clone(), you, Point::new(400.0, 300.0)),
    );
    let own = app.win.menu.as_ref().expect("one's own menu");
    assert!(own.volumes.is_none());
    assert!(
        own.rows
            .iter()
            .all(|row| row.act == crate::menus::MenuAct::Grid)
    );
    app.win.menu = None;
    let _ = crate::call::update(
        &mut app,
        Event::Person(room, "bob".into(), Point::new(400.0, 300.0)),
    );
    let volumes = app.win.menu.as_ref().and_then(|menu| menu.volumes.as_ref());
    assert_eq!(volumes.map(|volumes| volumes.name.as_str()), Some("Bob"));
    assert!(shows(&app, "User volume"));
    assert!(!shows(&app, "Stream volume"), "Bob isn't streaming");
    let gain = || backcord_core::volume::get(backcord_core::volume::Kind::Voice, "bob");
    let _ = crate::call::update(&mut app, Event::Volume(false, 50, false));
    let halved = gain();
    assert!(halved < 1.0, "plays quieter while dragged: {halved}");
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    assert!(stored().is_empty(), "a drag's steps aren't saved");
    let _ = crate::call::update(&mut app, Event::Volume(false, 50, true));
    assert_eq!(stored().get("bob"), Some(&halved));
    // Back at its default it's forgotten.
    let default =
        backcord_core::volume::to_slider(backcord_core::volume::Kind::Voice.default_gain());
    let _ = crate::call::update(&mut app, Event::Volume(false, default.round() as u32, true));
    assert!(stored().is_empty());
}

/// Someone else in the preview's call, by a name of the test's own: the
/// volumes are one table for every window.
fn with_person(person: &str) -> (App, tempfile::TempDir) {
    let (mut app, folder, room) = in_call();
    super::change(&mut app, |state| {
        let mut other = state.voice.participants[0].clone();
        other.id = format!("preview-{person}");
        other.person = person.into();
        other.user = "Carla".into();
        other.local = false;
        state.voice.participants.push(other);
    });
    let at = Point::new(400.0, 300.0);
    let _ = crate::call::update(&mut app, Event::Person(room, person.into(), at));
    assert!(app.win.menu.is_some());
    (app, folder)
}

#[test]
fn someones_volume_at_0_100_and_the_top_holds_after_a_restart() {
    use backcord_core::volume::{Kind, MAX, get, set};
    let person = "volume-ends";
    let (mut app, folder) = with_person(person);
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    let _ = crate::call::update(&mut app, Event::Volume(false, 100, true));
    assert_eq!(get(Kind::Voice, person), 1.0, "as they come");
    assert!(stored().is_empty());
    // Over the top is the top.
    let _ = crate::call::update(&mut app, Event::Volume(false, 9999, true));
    assert!((get(Kind::Voice, person) - 3.991).abs() < 1e-3);
    assert!(get(Kind::Voice, person) <= MAX);
    let shown = app.win.menu.as_ref().and_then(|menu| menu.volumes.as_ref());
    assert_eq!(shown.map(|volumes| volumes.voice), Some(400));
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, true));
    assert_eq!(get(Kind::Voice, person), 0.0, "silent");
    assert_eq!(stored().get(person), Some(&0.0));
    // The stream's is its own.
    assert_eq!(get(Kind::Stream, person), Kind::Stream.default_gain());
    // Started again, before they join.
    drop(app);
    set(Kind::Voice, person, 1.0);
    let _app = super::start(&folder, true);
    assert_eq!(get(Kind::Voice, person), 0.0, "still silent");
}

#[test]
fn a_volume_still_moving_as_its_menu_goes_is_kept() {
    let person = "volume-left";
    let (mut app, folder) = with_person(person);
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, false));
    let _ = app.settle();
    assert!(stored().is_empty(), "its menu shows: the drag goes on");
    // Escape, or the call going, with the handle held.
    app.win.menu = None;
    let _ = app.settle();
    assert_eq!(stored().get(person), Some(&0.0), "as it's heard");
    // The button lifts after: nothing more to say.
    let _ = crate::call::update(&mut app, Event::Volume(false, 80, true));
    assert_eq!(stored().get(person), Some(&0.0));
}

#[test]
fn both_of_someones_volumes_moved_at_once_are_kept_also_as_it_quits() {
    use backcord_core::volume::{Kind, get};
    let person = "volume-both";
    let (mut app, folder) = with_person(person);
    let stored = || {
        let voice = crate::layout::Layout::read(folder.path()).voice;
        let of = |kept: &std::collections::BTreeMap<String, f32>| kept.get(person).copied();
        (of(&voice.volumes), of(&voice.stream_volumes))
    };
    // The wheel over one, then the other before the first was still.
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, false));
    let _ = crate::call::update(&mut app, Event::Volume(true, 200, false));
    assert_eq!(stored(), (Some(0.0), None));
    // Quit with the second still held, its menu open.
    let _ = app.quit();
    assert_eq!(stored(), (Some(0.0), Some(get(Kind::Stream, person))));
}

/// A stream's default isn't a whole number: the slider's nearest is it, and
/// the numbers beside that are themselves.
#[test]
fn a_streams_volume_beside_its_default_is_its_own() {
    use backcord_core::volume::{Kind, get, to_slider};
    let person = "volume-beside";
    let (mut app, _folder) = with_person(person);
    let default = Kind::Stream.default_gain();
    let shown = to_slider(default).round() as u32;
    for (value, own) in [(shown, false), (shown + 1, true), (shown - 1, true)] {
        let _ = crate::call::update(&mut app, Event::Volume(true, value, true));
        assert_eq!(get(Kind::Stream, person) != default, own, "{value}");
        assert_eq!(to_slider(get(Kind::Stream, person)).round() as u32, value);
    }
}

#[test]
fn a_devices_volume_still_moving_as_its_menu_goes_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 0, false));
    assert_eq!(backcord_core::volume::speakers(), 0.0);
    assert_eq!(stored().speaker_volume, None);
    crate::call::popups::close_popup(&mut app);
    assert_eq!(stored().speaker_volume, Some(0));
    crate::layout::Voice::default().play_volumes();
}

/// The call's details are at most `width` wide and inside the window, and
/// every text in them inside them: none spills past their edge, however
/// long.
fn assert_texts_inside(app: &App, width: f32) {
    use iced_test::{Simulator, selector::Candidate};
    let window = Rectangle::with_size(app.shell.frame);
    let mut ui = Simulator::with_size(iced::Settings::default(), window.size(), app.view());
    let (debug, popout) = (
        iced::widget::Id::new(crate::call::details::DEBUG_CARD),
        iced::widget::Id::new(crate::call::details::LINK_CARD),
    );
    let mut card = None;
    let mut texts: Vec<(String, Rectangle)> = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } if *id == debug || *id == popout => card = Some(bounds),
            Candidate::Text {
                content, bounds, ..
            } if card.is_some() => texts.push((content.to_owned(), bounds)),
            _ => {}
        }
        None::<()>
    });
    let card = card.expect("the call's details");
    assert!(
        card.width <= width + 0.5,
        "{} wide, at most {width}",
        card.width
    );
    assert!(
        card.x >= window.x && card.x + card.width <= window.width + 0.5,
        "{card:?} in {window:?}"
    );
    let inside = |bounds: &Rectangle| {
        bounds.x >= card.x - 0.5 && bounds.x + bounds.width <= card.x + card.width + 0.5
    };
    // The card's own texts come after it, and lie where it does.
    let mine: Vec<_> = texts
        .iter()
        .filter(|(_, bounds)| bounds.y >= card.y && bounds.y < card.y + card.height)
        .filter(|(_, bounds)| bounds.x < card.x + card.width && bounds.x + bounds.width > card.x)
        .collect();
    assert!(!mine.is_empty(), "texts in the card");
    for (content, bounds) in mine {
        assert!(
            inside(bounds),
            "{content:?} at {bounds:?} spills out of {card:?}"
        );
    }
}

#[test]
fn the_signal_opens_the_connections_details_with_their_tabs() {
    use crate::call::{DebugTab, LinkEvent, LinkTab};
    let (mut app, _folder, _) = in_call();
    assert!(
        !crate::call::details::link_measured(app.ctx()),
        "the preview doesn't measure"
    );
    let stats = voice::LinkStats {
        pings: vec![40, 80],
        loss: Some(1.5),
        privacy_code: Some("123456789012345678901234567890".into()),
        peers: vec![voice::PeerCode {
            user: "8".into(),
            key: "k1".into(),
            code: Some("111112222233333444445555566666777778888899999".into()),
        }],
        stream: Some(voice::StreamStats {
            engine: "h264_nvenc".into(),
            codec: "H264".into(),
            width: 1920,
            height: 1080,
            fps: 60,
            target_kbps: 4000,
            sent_kbps: 3812,
            keyframe_requests: 2,
            resent: 5,
            pacing: Some(voice::Pacing {
                target_kbps: 4000,
                sending_kbps: Some(3900),
                received_kbps: Some(3700),
                estimate_kbps: Some(6000),
                lost: Some(3),
                round_trip_ms: Some(48),
                lowest_ms: Some(40),
            }),
            privacy_code: Some("999998888877777666665555544444".into()),
        }),
        incoming: vec![voice::IncomingVideo {
            user: "8".into(),
            stream: false,
            width: 1280,
            height: 720,
            fps: 30,
            kbps: 2100,
            decoded: Some(voice::Decoded {
                decoder: "FFmpeg H264".into(),
                shown_fps: 24,
                errors: 1,
                freezes: 2,
                freeze_ms: 650,
            }),
            inbound: Some(backcord_core::backcord_discord::inbound::InboundStats {
                codec: "H264".into(),
                packets: 990,
                lost: 10,
                jitter_ms: 4,
                gap_ms: 180,
                nacks: 3,
                nacked: 12,
                ..Default::default()
            }),
        }],
        server: Some("c-mxp06-1a2b3c4d.discord.media:443".into()),
        sent_kbps: Some(4200),
        received_kbps: Some(2300),
        camera: Some(voice::Pacing {
            target_kbps: 900,
            sending_kbps: Some(850),
            ..voice::Pacing::default()
        }),
        speakers: vec![voice::SpeakerAudio {
            user: "8".into(),
            received: 998,
            lost: 2,
            late: 1,
            duplicates: 0,
            cushion_ms: 60,
            concealed: 7,
            recovered: 2,
            kbps: 40,
            bytes: 120_000,
            buffered_ms: 40,
            rebuffers: 3,
            level: Some(-24),
        }],
        sections: vec![
            voice::Section {
                title: "Transport",
                place: voice::Place::Overview,
                lines: vec![
                    ("Protocol:", "UDP".into()),
                    ("Transport encryption:", "aead_aes256_gcm_rtpsize".into()),
                    ("Audio SSRC:", "424242".into()),
                ],
            },
            voice::Section {
                title: "Failures",
                place: voice::Place::Overview,
                lines: vec![("Send errors:", "0".into())],
            },
            voice::Section {
                title: "Audio out",
                place: voice::Place::AudioOut,
                lines: vec![("Encoder bitrate:", "128 kbit/s".into())],
            },
            voice::Section {
                title: "Video out",
                place: voice::Place::VideoOut,
                lines: vec![
                    ("Keyframes sent:", "17".into()),
                    ("NACKs received:", "5".into()),
                ],
            },
            voice::Section {
                title: "End-to-end encryption",
                place: voice::Place::Encryption,
                lines: vec![("Epoch:", "4".into()), ("People in the group:", "3".into())],
            },
        ],
        timings: vec![
            voice::Timing {
                name: "receive packet".into(),
                count: 2_000,
                total_us: 400_000,
                max_us: 12_000,
                slow: 1,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "20 ms audio tick".into(),
                timer: true,
                count: 500,
                total_us: 200_000,
                max_us: 3_000,
                slow: 0,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "camera: encode".into(),
                count: 300,
                total_us: 1_500_000,
                max_us: 9_000,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "camera: picture to sent".into(),
                count: 300,
                total_us: 3_000_000,
                max_us: 25_000,
                p50_us: Some(9_000),
                p95_us: Some(20_000),
                ..voice::Timing::default()
            },
        ],
    };
    app.client.app.state.voice.link = Some(voice::Link::new(move || stats.clone()));
    let _ = app.sync();
    assert!(crate::call::details::link_measured(app.ctx()));
    // The pointer on the signal reads the ping for its tooltip.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Pointed(true)));
    assert!(app.call.details.stats.is_some());
    let _ = crate::call::update(&mut app, Event::Open(Popup::Link));
    for words in [
        "Average ping:",
        "60 ms",
        "Last ping:",
        "Voice server:",
        "Milan (c-mxp06-1a2b3c4d)",
        "80 ms",
        "1.5%",
        "100 ms",
        "50 ms",
        "Connection",
        "Stream",
        "Debug",
        "Secure connection",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // What only the debug panel shows.
    let debugging = [
        "Total sent:",
        "Bandwidth",
        "Audio",
        "Incoming",
        "Trace route",
        "Copy stats",
        "Overview",
    ];
    for words in debugging {
        assert!(!shows(&app, words), "{words} behind Debug");
    }
    assert!(!shows(&app, "Privacy"), "alone, no code to compare");
    // Someone else joins to compare it with.
    let voice = &mut app.client.app.state.voice;
    let mut other = voice.participants[0].clone();
    other.id = "other".into();
    voice.participants.push(other);
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Privacy").expect("the privacy tab");
    });
    assert_eq!(app.call.details.tab, LinkTab::Privacy);
    assert!(shows(&app, "Voice Privacy Code"));
    assert!(shows(&app, "67890"));
    // The shared screen's, which its viewers see too.
    assert!(shows(&app, "Stream Privacy Code"));
    assert!(shows(&app, "Your screen"));
    assert!(shows(&app, "88888"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Copy));
    assert!(shows(&app, "Copied"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopiedDone));
    assert!(shows(&app, "Copy"));
    // Each other person's code, to verify them by, remembered with their
    // key; a key changed since says so. Under the stream's codes, a scroll
    // down; without a stream, at once.
    if let Some(stream) = app
        .call
        .details
        .stats
        .as_mut()
        .and_then(|stats| stats.stream.as_mut())
    {
        stream.privacy_code = None;
    }
    assert!(shows(&app, "Verify People"));
    assert!(shows(
        &app,
        "11111 22222 33333 44444 55555 66666 77777 88888 99999"
    ));
    interact(&mut app, |ui| {
        ui.click("Mark as Verified").expect("Mark as Verified");
    });
    assert_eq!(
        app.layout.dave_verified.get("8").map(String::as_str),
        Some("k1")
    );
    assert!(shows(&app, "Verified"));
    assert!(shows(&app, "Unverify"));
    app.layout.dave_verified.insert("8".into(), "k0".into());
    assert!(shows(&app, "Key changed"));
    assert!(shows(&app, "Mark as Verified"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Tab(LinkTab::Stream)));
    for words in [
        "NVENC on the GPU",
        "H264",
        "1920×1080 at 60 fps",
        "3.8 Mbit/s",
        "4.0 Mbit/s",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::WIDTH);
    // The Debug button opens the debug panel in the popout's place.
    interact(&mut app, |ui| {
        ui.click("Debug").expect("the debug button");
    });
    assert!(app.call.details.debug);
    for words in debugging {
        assert!(shows(&app, words), "{words} in the debug panel");
    }
    for words in [
        "Total received:",
        "4.2 Mbit/s",
        "2.3 Mbit/s",
        "c-mxp06-1a2b3c4d.discord.media:443",
        "Region:",
        "Milan",
        "Encryption:",
        "Back",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Average ping:") || shows(&app, "Overview"));
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Bandwidth)),
    );
    for words in [
        "Camera",
        "Encoder target:",
        "900 kbit/s",
        "Sent, with resends:",
        "850 kbit/s",
        "Encoder output:",
        "Server estimate (REMB):",
        "6.0 Mbit/s",
        "Loss in the last report:",
        "1.2%",
        "Lowest round trip:",
        "40 ms",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // The camera's stages, found by the search.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("stages".into())));
    for words in [
        "Camera stages",
        "encode",
        "300 · 5.0 ms · 9.0 ms · 0 slow",
        "picture to sent",
        "300 · 10.0 ms · 25.0 ms · 0 slow · p50 9.0 ms · p95 20.0 ms",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Encoder target:"), "the rest filtered out");
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    // The microphone measured lately shows its level.
    backcord_core::backcord_discord::level::MICROPHONE_IN.note((-30.0, -20.0));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    for words in [
        "Input level:",
        "-30.0 dBFS (peak -20.0)",
        "dBFS",
        "-24 dBFS",
        "Person",
        "Recv.",
        "998",
        "2 (0.2%)",
        "60 ms",
        "40 kbit/s",
        "120.0 kB",
        "Rebuf.",
        "Audio out",
        "Encoder bitrate:",
        "128 kbit/s",
        "Audio devices",
        "Noise suppression:",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Encryption)),
    );
    for words in [
        "End-to-end encryption",
        "Epoch:",
        "4",
        "People in the group:",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // Each video coming in, all that's measured of it.
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Incoming)),
    );
    for words in [
        "Codec:",
        "H264",
        "Decoder:",
        "FFmpeg H264 on the CPU",
        "Shown:",
        "24 fps",
        "Freezes:",
        "2 (650 ms)",
        "Decode errors:",
        "Packets lost:",
        "10 (1.0%)",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("nack".into())));
    assert!(shows(&app, "NACKs sent:") && shows(&app, "3 (12 packets)"));
    assert!(!shows(&app, "Freezes:") && !shows(&app, "Codec:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("jitter".into())));
    assert!(shows(&app, "Jitter:") && shows(&app, "4 ms"));
    assert!(!shows(&app, "NACKs sent:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Engine)));
    for words in [
        "BACKCORD version:",
        "Tasks",
        "receive packet",
        "2000 · 0.2 ms · 12.0 ms · 1 slow",
        "Timers, how late",
        "20 ms audio tick",
        "500 · 0.4 ms · 3.0 ms · 0 slow",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // The search keeps the rows whose label holds it, whatever the case,
    // on every tab, and a section whole when its title does.
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Overview)),
    );
    assert!(shows(&app, "Audio SSRC:") && shows(&app, "Voice server:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("ssrc".into())));
    assert!(shows(&app, "Audio SSRC:") && shows(&app, "424242"));
    for gone in [
        "Voice server:",
        "Protocol:",
        "Send errors:",
        "Average ping:",
    ] {
        assert!(!shows(&app, gone), "{gone} filtered out");
    }
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("TRANSPORT".into())));
    assert!(shows(&app, "Protocol:") && shows(&app, "Audio SSRC:"));
    assert!(!shows(&app, "Send errors:"));
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Bandwidth)),
    );
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("nack".into())));
    assert!(shows(&app, "NACKs received:") && !shows(&app, "Keyframes sent:"));
    assert!(!shows(&app, "Encoder target:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Engine)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("tick".into())));
    assert!(shows(&app, "20 ms audio tick") && !shows(&app, "receive packet"));
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("rebuf".into())));
    assert!(shows(&app, "998"), "the table holds a column searched");
    assert!(!shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("zzz".into())));
    assert!(!shows(&app, "998") && !shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    assert!(shows(&app, "998") && shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::TraceRoute)),
    );
    for words in ["Trace route to c-mxp06-1a2b3c4d.discord.media", "Start"] {
        assert!(shows(&app, words), "{words}");
    }
    // A trace's progress shows as it comes, but not an earlier trace's.
    let mut hops = Vec::new();
    for number in 1..=30 {
        let mut hop = backcord_core::trace_route::Hop::new(
            number,
            Some(format!("2001:db8:85a3:8d3:1319:8a2e:370:{number}")),
        );
        hop.take(&[Some(3), None]);
        hop.pinged = true;
        hops.push(hop);
    }
    hops[0].address = Some("192.168.1.1".into());
    let traced = backcord_core::trace_route::Trace {
        host: "c-mxp06-1a2b3c4d.discord.media".into(),
        hops,
        done: true,
        ..Default::default()
    };
    app.call.details.traces = 2;
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Traced(1, traced.clone())));
    assert!(app.call.details.trace.is_none(), "an earlier trace's");
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Traced(2, traced)));
    for words in ["192.168.1.1", "50%", "Run again", "Copy report"] {
        assert!(shows(&app, words), "{words}");
    }
    // Thirty routers scroll inside the panel, which stays in the window.
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopyStats));
    assert!(app.call.details.stats_copied);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopiedDone));
    assert!(!app.call.details.stats_copied);
    // In a narrow window the panel narrows, its texts still inside it.
    let frame = app.shell.frame;
    app.shell.frame = Size::new(420.0, frame.height);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    assert_texts_inside(&app, 420.0 - 16.0);
    app.shell.frame = frame;
    // Back returns to the popout.
    interact(&mut app, |ui| {
        ui.click("Back").expect("the back button");
    });
    assert!(!app.call.details.debug);
    assert!(shows(&app, "Debug"));
    assert!(!shows(&app, "Copy stats"));
    // Closing the popout leaves the debug panel too.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Debug(true)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("ping".into())));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(!app.call.details.debug);
    assert!(
        app.call.details.filter.is_empty(),
        "the search goes with it"
    );
    let _ = crate::call::update(&mut app, Event::Open(Popup::Link));
    assert!(shows(&app, "Debug") && !shows(&app, "Copy stats"));
    // Closed with the pointer gone, nothing is copied out of the call.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Pointed(false)));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(app.call.details.stats.is_none());
    assert_eq!(app.call.details.tab, LinkTab::Connection);
}

#[test]
fn the_banners_show_over_a_voice_channels_call_too() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.notice = Some("Discord asked BACKCORD to slow down.".into());
    });
    assert!(crate::call::stage::voice_selected(&app), "the call's view");
    assert!(shows(&app, "Discord asked BACKCORD to slow down."));
}

#[test]
fn cameras_are_made_at_the_windows_pixels_on_a_scaled_display() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        state.voice.participants[0].video = Some(camera);
    });
    let (width, height) = feed.shown_at().expect("made for its tile");
    let id = app.shell.window.expect("the window");
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Scaled(
        id, 2.0,
    )));
    let (wide, tall) = feed.shown_at().expect("made for its tile");
    assert!(
        wide.abs_diff(width * 2) <= 1 && tall.abs_diff(height * 2) <= 1,
        "{width}x{height} at 100%, {wide}x{tall} at 200%"
    );
}

/// Pop Out User: someone's camera in a window of its own, made at that
/// window's size, which can float above other apps; closing it gives the
/// tile back to the call, as does their camera going.
#[test]
fn a_camera_pops_out_into_its_own_window_and_back() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let frame = app.shell.frame;
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    assert_ne!(Some(id), app.shell.window, "a window of its own");
    assert_eq!(app.title(id), "Bob - BACKCORD");
    assert!(crate::call::stage::corner(&app) == crate::call::stage::Pip::None);
    // Resized, its camera is made at its size; the main window keeps its own.
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::ResizedIn(
        id,
        Size::new(800.0, 450.0),
    )));
    assert_eq!(app.shell.frame, frame);
    let scale = app.device_scale();
    assert_eq!(
        feed.shown_at(),
        Some((
            (800.0 * scale).round() as u32,
            (450.0 * scale).round() as u32
        ))
    );
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(800.0, 450.0),
        app.view_of(id),
    );
    assert!(ui.find("Bob").is_ok(), "its name, under the pointer");
    drop(ui);
    let _ = crate::call::update(&mut app, Event::PopoutOnTop(id, true));
    assert!(app.call.popouts[0].on_top);
    // Asked for again, it comes to the front; another has its own window.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    assert_eq!(app.call.popouts.len(), 1);
    super::change(&mut app, |state| {
        let mut amy = state.voice.participants[0].clone();
        amy.id = "preview-amy".into();
        amy.person = "amy".into();
        amy.user = "Amy".into();
        amy.local = false;
        amy.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(amy);
    });
    let _ = crate::call::update(&mut app, Event::PopOut("preview-amy".into()));
    assert_eq!(app.call.popouts.len(), 2);
    let amy = app.call.popouts[1].id;
    assert_eq!(app.title(amy), "Amy - BACKCORD");
    assert_eq!(app.title(id), "Bob - BACKCORD");
    let _ = crate::call::update(&mut app, Event::PopIn(amy));
    assert!(!crate::call::popout::is_popout(&app, amy), "hers alone");
    // Its close button returns it.
    let _ = app.update(crate::app::Message::Shell(
        crate::shell::Event::CloseRequested(id),
    ));
    assert!(app.call.popouts.is_empty());
    // Out again, it closes by itself as the camera goes.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    assert_eq!(app.call.popouts.len(), 1);
    super::change(&mut app, |state| {
        state
            .voice
            .participants
            .retain(|person| person.id != "preview-bob");
    });
    assert!(app.call.popouts.is_empty());
}

/// `popout` resized to `size`, and that size in pixels.
fn popout_sized(app: &mut App, popout: iced::window::Id, size: Size) -> (u32, u32) {
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::ResizedIn(
        popout, size,
    )));
    let scale = app.device_scale();
    (
        (size.width * scale).round() as u32,
        (size.height * scale).round() as u32,
    )
}

/// A camera popped out while its tile shows too is made for whichever shows
/// it larger, so neither is blurred, and for the pop-out alone while the
/// main window is minimized.
#[test]
fn a_camera_popped_out_stays_sharp_in_its_larger_tile() {
    let (mut app, _folder, _) = in_call();
    let frame = app.shell.frame;
    let main = |app: &mut App, size| {
        let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Resized(
            size,
        )));
    };
    main(&mut app, frame);
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    app.call.focus = Some(crate::call::Focus::Person("preview-bob".into()));
    crate::call::stage::place_videos(&mut app);
    let large = feed.shown_at().expect("made for its tile");
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    let small = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    assert!(small.0 < large.0);
    assert_eq!(feed.shown_at(), Some(large), "its large tile stays sharp");
    // Taller than the tile, but the picture is smaller in it.
    let tall = popout_sized(&mut app, id, Size::new(300.0, 900.0));
    assert!(tall.1 > large.1);
    assert_eq!(feed.shown_at(), Some(large), "by the picture's own size");
    let huge = popout_sized(&mut app, id, Size::new(1600.0, 900.0));
    assert_eq!(feed.shown_at(), Some(huge), "the pop-out is the larger");
    let small = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    assert_eq!(feed.shown_at(), Some(large), "back down as it shrinks");
    main(&mut app, Size::ZERO);
    assert_eq!(feed.shown_at(), Some(small), "its tile is out of sight");
    main(&mut app, frame);
    assert_eq!(feed.shown_at(), Some(large));
    let _ = crate::call::update(&mut app, Event::PopIn(id));
    assert_eq!(feed.shown_at(), Some(large));
}

/// Minimized a while, a camera went on being sent and decoded for nobody. Its
/// last picture is there as the window comes back, and it's asked for again.
#[test]
fn a_long_minimized_windows_cameras_rest() {
    let (mut app, _folder, _) = in_call();
    let frame = app.shell.frame;
    let shell = |app: &mut App, event| {
        let _ = app.update(crate::app::Message::Shell(event));
    };
    shell(&mut app, crate::shell::Event::Resized(frame));
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let shown = feed.shown_at();
    assert!(shown.is_some(), "made for its tile");
    shell(&mut app, crate::shell::Event::Resized(Size::ZERO));
    assert!(!app.shell.rested, "a short while changes nothing");
    let sized = app.shell.sized;
    shell(&mut app, crate::shell::Event::LongMinimized(sized));
    assert_eq!(feed.shown_at(), None, "not asked for");
    assert!(app.video.has("preview-bob"), "its last picture stays");
    shell(&mut app, crate::shell::Event::Resized(frame));
    assert_eq!(feed.shown_at(), shown, "asked for again");
    // Popped out, it's seen with the main window minimized.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    let out = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    shell(&mut app, crate::shell::Event::Resized(Size::ZERO));
    let sized = app.shell.sized;
    shell(&mut app, crate::shell::Event::LongMinimized(sized));
    assert_eq!(feed.shown_at(), Some(out));
}

/// A stream popped out while its tile shows too is asked for at one size,
/// the larger, whichever window drew last.
#[test]
fn a_stream_popped_out_is_made_at_one_size_whichever_window_draws() {
    let (mut app, _folder, _) = in_call();
    let frames = std::sync::Arc::new(backcord_core::frames::Frames::create(64, 36).unwrap());
    let writer =
        backcord_core::frames::Writer::open(&frames.path().expect("its file")).expect("opened");
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.streaming = true;
        state.voice.participants.push(bob);
        state.voice.watching.push(voice::Watching {
            user: "bob".into(),
            name: "Bob".into(),
            opening: false,
            frames: Some(frames),
            viewers: Vec::new(),
            quality: None,
            paused: false,
        });
    });
    app.video.put("stream:bob", (64, 36));
    app.call.focus = Some(crate::call::Focus::Stream("bob".into()));
    crate::call::stage::place_videos(&mut app);
    let main = app.shell.window.expect("the window");
    let frame = app.shell.frame;
    // What the worker is asked for once that window drew.
    let asked = |app: &App, id, size| {
        super::drawn(&mut iced_test::Simulator::with_size(
            iced::Settings::default(),
            size,
            app.view_of(id),
        ));
        writer.shown().expect("a size asked for").0
    };
    let large = asked(&app, main, frame);
    let _ = crate::call::update(&mut app, Event::PopOut("stream:bob".into()));
    let id = app.call.popouts[0].id;
    let size = Size::new(1600.0, 900.0);
    let huge = popout_sized(&mut app, id, size);
    assert!(huge.0 > large.0);
    assert_eq!(asked(&app, id, size), huge);
    assert_eq!(asked(&app, main, frame), huge, "the tile takes it so too");
    let size = Size::new(320.0, 180.0);
    let small = popout_sized(&mut app, id, size);
    assert!(small.0 < large.0);
    assert_eq!(asked(&app, main, frame), large, "back down as it shrinks");
    assert_eq!(asked(&app, id, size), large, "its large tile stays sharp");
    let _ = popout_sized(&mut app, id, Size::new(1600.0, 900.0));
    let _ = crate::call::update(&mut app, Event::PopIn(id));
    assert_eq!(asked(&app, main, frame), large, "its tile's alone again");
}

#[test]
fn a_camera_without_a_frame_yet_shows_a_placeholder_and_their_name() {
    let (mut app, _folder, _) = in_call();
    // Bob's camera is on, but no frame has come.
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    assert!(crate::call::stage::voice_selected(&app), "the call's view");
    // His tile has his name at its foot, over a placeholder with the
    // cubes going round, until the first frame.
    assert!(shows(&app, "Bob"), "his tile's name");
    assert!(loading(&app), "the placeholder");
    app.video.put("preview-bob", (64, 36));
    assert!(!loading(&app), "his camera, from its first frame");
    assert!(shows(&app, "Bob"));
}

/// Someone joining, sorted before a camera in the list, or leaving moves
/// its tile: its last frame stays, it doesn't fade in again, and it's
/// still made for its tile.
#[test]
fn a_camera_stays_steady_as_people_come_and_go() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let mut first = app.video.first("preview-bob").expect("his first frame");
    let template = app.client.state().voice.participants[1].clone();
    let person = move |id: String| {
        let mut person = template.clone();
        (person.id, person.person, person.user) = (id.clone(), id.clone(), id);
        person.video = None;
        person
    };
    let al = person("al".into());
    super::change(&mut app, move |state| {
        state.voice.participants.insert(1, al);
    });
    let steady = |app: &App, first| {
        app.video.has("preview-bob")
            && app.video.first("preview-bob") == Some(first)
            && feed.shown_at().is_some()
    };
    assert!(steady(&app, first), "Al joined before him");
    // A crowd before him that scrolls, scrolled down to him; then they
    // leave, and the rest fits.
    let crowd: Vec<_> = (0..30).map(|at| person(format!("crowd-{at}"))).collect();
    super::change(&mut app, move |state| {
        state.voice.participants.splice(1..1, crowd);
    });
    let (_, _, _, content) = crate::call::stage::stage(&app);
    let bottom = content - crate::call::stage::stage_size(&app).height;
    assert!(bottom > 0.0, "the crowd scrolls");
    let _ = app.update(crate::app::Message::Call(Event::Scrolled(bottom)));
    app.video.put("preview-bob", (64, 36));
    first = app.video.first("preview-bob").expect("his frame, in sight");
    assert!(steady(&app, first));
    super::change(&mut app, |state| {
        state
            .voice
            .participants
            .retain(|person| !person.id.starts_with("crowd-"));
    });
    assert!(steady(&app, first), "the crowd left while scrolled");
    assert_eq!(app.call.scrolled, 0.0, "nothing to scroll");
}

/// The decorations of those in the call show round their avatars and play
/// while it's in sight, one picture for all who wear the same; Reduce
/// motion holds them still, and hidden ones aren't asked for.
#[test]
fn decorations_play_on_the_calls_tiles_one_picture_for_all_who_share_it() {
    let (mut app, _folder, _) = in_call();
    let still = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    let playing = crate::looks::animated_url(still);
    let moves = super::animated_emoji();
    let (at, picture) = (playing.clone(), moves.clone());
    super::change(&mut app, move |state| {
        let mut you = state.voice.participants[0].clone();
        you.video = None;
        you.decoration = Some(still.into());
        // Five people, so the grid has more than one row: one a bot, who
        // wears none.
        state.voice.participants = (0..5)
            .map(|index| {
                let mut person = you.clone();
                if index > 0 {
                    person.id = format!("preview-{index}");
                    person.person = format!("someone-{index}");
                    person.user = format!("Someone {index}");
                    person.local = false;
                }
                if index == 4 {
                    person.decoration = None;
                }
                person
            })
            .collect();
        state.pictures.insert(at, picture);
    });
    assert_eq!(
        crate::call::stage::decorations(&app),
        [still; 4],
        "all but the bot's"
    );
    let asked = |app: &App, url: &str| app.pictures_shown(false).iter().any(|got| got == url);
    assert!(asked(&app, still) && asked(&app, &playing));
    let players = |app: &App| {
        super::redraw(app);
        let address = std::sync::Arc::as_ptr(&moves) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().filter(|key| key.0 == address).count()
    };
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert_eq!(players(&app), 1, "one for the four who wear it");
    app.layout.prefs.reduce_motion = Some(true);
    assert_eq!(players(&app), 0, "still");
    assert!(asked(&app, still) && !asked(&app, &playing));
    app.layout.prefs.reduce_motion = None;
    super::change(&mut app, |state| state.cosmetics.decorations = false);
    assert!(!asked(&app, still) && !asked(&app, &playing));
    assert_eq!(players(&app), 0, "turned off");
}

/// Whether a camera's placeholder shows on the stage.
fn loading(app: &App) -> bool {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.find(iced::widget::Id::new(crate::call::stage::CAMERA_LOADING))
        .is_ok()
}

/// With Phoenix's animations, the tiles slide to their new places when
/// someone joins, from where they were; a window resized moves them at
/// once, frame by frame.
#[test]
fn tiles_slide_when_people_come_but_not_when_the_window_resizes() {
    use backcord_iced_kit::widgets::tile_motion::Way;
    backcord_iced_kit::widgets::motion::set_phoenix(true);
    let (mut app, _folder, _) = in_call();
    let _ = app.view();
    let you = app.client.state().voice.participants[0].id.clone();
    let offset = |app: &App| {
        let glides = app.call.glides.borrow();
        glides.at.get(&you).map(|&(_, from, _)| from)
    };
    assert_eq!(offset(&app), Some(Way::HOME), "first shown in place");
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    let _ = app.view();
    let slid = offset(&app).expect("still there");
    assert_ne!(slid, Way::HOME, "glides from its old place and size");
    assert_eq!(
        app.call.glides.borrow().joined.len(),
        1,
        "the one who came grows in, the one there doesn't"
    );
    app.window = Size::new(app.window.width - 120.0, app.window.height);
    let _ = app.view();
    assert_eq!(offset(&app), Some(Way::HOME), "resized: at once");
    // Another made large: they glide too.
    crate::call::stage::focus_tile(&mut app, Some(0));
    let _ = app.view();
    assert_ne!(offset(&app), Some(Way::HOME), "to its place and size");
    crate::call::stage::focus_tile(&mut app, None);
    // Drawn, then gone: the one who left is still drawn on their way out.
    super::drawn(&mut iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.shell.frame,
        app.view(),
    ));
    let (tiles, going) = app.call.leaving.count();
    assert!(tiles > 1 && going == 0, "{tiles} drawn, {going} going");
    super::change(&mut app, |state| {
        state.voice.participants.pop();
    });
    let _ = app.view();
    assert_eq!(app.call.leaving.count(), (tiles - 1, 1));
    // Off the stage nothing is kept.
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    crate::call::stage::place_videos(&mut app);
    assert_eq!(app.call.leaving.count(), (0, 0));
    assert!(app.call.glides.borrow().keys.is_empty());
    backcord_iced_kit::widgets::motion::set_phoenix(false);
}

#[test]
fn the_call_this_account_is_in_lists_it_first_under_its_channel() {
    let (mut app, _folder, room) = in_call();
    let person = |id: &str, name: &str| backcord_core::chat::VoicePerson {
        id: id.into(),
        name: name.into(),
        avatar: None,
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        elsewhere: false,
        tag: None,
        style: None,
        color: None,
    };
    // Discord lists a channel's people by name; this account is among them.
    let you = app.client.state().voice.participants[0].person.clone();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![
            person("ann", "Ann Listed"),
            person("bob", "Bob Listed"),
            person(&you, "Zed Listed"),
        ];
    });
    let mut at = Vec::new();
    interact(&mut app, |ui| {
        for name in ["Zed Listed", "Ann Listed", "Bob Listed"] {
            at.push(last(ui, name).y);
        }
    });
    // This account first, then the call's others in its order, then
    // anyone the call hasn't got yet.
    assert!(at[0] < at[2] && at[2] < at[1], "{at:?}");
}

#[test]
fn the_large_tile_full_screen_puts_the_window_full_screen() {
    use crate::app::Message;
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    assert_eq!(app.call.screen, None, "large isn't full screen");
    let _ = app.update(Message::Call(Event::Full(true)));
    assert_eq!(
        app.call.screen,
        Some((id, false)),
        "the window goes full screen"
    );
    // Escape leaves it, and the window goes back.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!app.call.full);
    assert_eq!(app.call.screen, None);
    // A window the desktop made full screen is left so.
    app.shell.full_screen = true;
    let _ = app.update(Message::Call(Event::Full(true)));
    assert_eq!(app.call.screen, Some((id, true)));
    // Leaving the call leaves full screen too.
    let _ = app.update(Message::Call(Event::Leave));
    assert!(!crate::call::stage::full_shown(&app));
    assert_eq!(app.call.screen, None);
}

#[test]
fn a_window_closed_with_the_large_tile_full_screen_opens_again_as_a_window() {
    use crate::app::Message;
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    let _ = app.update(Message::Call(Event::Full(true)));
    // As the window said, once it was.
    app.shell.full_screen = true;
    // Closed, as to the tray.
    let _ = app.update(Message::Shell(crate::shell::Event::Closed(id)));
    assert!(!app.call.full, "the tile is back in the call");
    assert_eq!(app.call.screen, None);
    assert!(!app.shell.full_screen, "the next window isn't full screen");
}

#[test]
fn switching_with_only_the_systems_dialog_opens_it_with_no_menu() {
    use crate::call::popups::Share;
    let share = |switching, dialog, cameras: &[&str]| Share {
        screens: vec![],
        windows: vec![],
        cameras: cameras.iter().map(|&camera| camera.into()).collect(),
        sources: vec![],
        dialog,
        pick: 0,
        quality: Default::default(),
        switching,
        tab: crate::call::popups::share::ShareTab::Screens,
        gear: false,
        notify: false,
        in_server: true,
        glancing: None,
    };
    assert!(share(true, true, &[]).dialog_alone());
    assert!(
        !share(false, true, &[]).dialog_alone(),
        "Go Live's menu has the quality"
    );
    assert!(
        !share(true, true, &["Webcam"]).dialog_alone(),
        "a camera to pick"
    );
    assert!(!share(true, false, &[]).dialog_alone());
    // Listed so while sharing, nothing opens and nothing waits.
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
        });
    });
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(
        &mut app,
        Event::Share(crate::call::ShareEvent::Listed(
            count,
            std::sync::Arc::new(crate::call::Listing(vec![])),
        )),
    );
    if backcord_core::stream_worker::portal_picks() {
        assert_eq!(app.call.popup, None, "the dialog, no menu");
        assert!(app.call.share.is_none());
    } else {
        assert_eq!(app.call.popup, Some(Popup::Share));
    }
}

/// Go Live's gear has Discord's stream options: "Hide stream preview", the
/// account's own setting, and in a server's call "Notify my friends in the
/// server", which a DM's call leaves out.
#[test]
fn go_lives_gear_offers_hiding_the_preview_and_telling_friends() {
    use crate::call::ShareEvent;
    use crate::call::popups::Share;
    let (mut app, _folder, _) = in_call();
    let open = |app: &mut App, in_server| {
        app.call.share = Some(Share {
            screens: vec![],
            windows: vec![],
            cameras: vec![],
            sources: vec![],
            dialog: false,
            pick: 0,
            quality: Default::default(),
            switching: false,
            tab: crate::call::popups::share::ShareTab::Screens,
            gear: true,
            notify: false,
            in_server,
            glancing: None,
        });
        app.call.popup = Some(Popup::Share);
    };
    open(&mut app, true);
    assert!(shows(&app, "Hide stream preview"));
    assert!(shows(&app, "Notify my friends in the server"));
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Notify));
    assert!(app.call.share.as_ref().is_some_and(|share| share.notify));
    open(&mut app, false);
    assert!(shows(&app, "Hide stream preview"));
    assert!(
        !shows(&app, "Notify my friends in the server"),
        "a DM's stream tells nobody"
    );
}

#[test]
fn someones_voice_menu_offers_the_cores_rows_with_an_icon_on_each() {
    use backcord_core::application::{MenuChoice, member_server};
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.layout.developer_mode = true;
    let _ = app.sync();
    let lounge = "discord:10:12";
    let choices = app.client.app.voice_person_choices(lounge, "4");
    assert!(choices.contains(&MenuChoice::Profile) && choices.contains(&MenuChoice::CopyId));
    let _ = crate::call::update(
        &mut app,
        Event::Person(lounge.into(), "4".into(), Point::new(400.0, 300.0)),
    );
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("Dave's voice menu");
    let mut shown: Vec<_> = menu
        .rows
        .iter()
        .filter(|row| row.act != crate::menus::MenuAct::Fold)
        .map(|row| row.label.as_ref())
        .filter(|label| *label != "Follow")
        .collect();
    let mut listed: Vec<_> = choices
        .iter()
        .map(|&choice| crate::place_menus::label(choice))
        .collect();
    // Its voice rows on top, the rest in their sections: every row the
    // core offers, nothing dropped.
    assert_eq!(
        shown.first().copied(),
        listed.first().copied(),
        "Profile first"
    );
    shown.sort_unstable();
    listed.sort_unstable();
    assert_eq!(shown, listed, "the core's rows");
    for row in &menu.rows {
        assert!(row.icon.is_some(), "{} has its icon", row.label);
    }
}

/// The voice channel's call over the whole screen: its tiles alone, the
/// window full screen, the chat beside them once its button opens it, and
/// Escape or the button again back.
#[test]
fn a_voice_channels_call_goes_full_screen_with_its_chat_beside_it() {
    use crate::app::Message;
    use crate::call::stage::{stage_size, theatre_shown, voice_chat_width};
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    assert!(crate::call::stage::voice_selected(&app));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(theatre_shown(&app));
    assert_eq!(
        app.call.screen,
        Some((id, false)),
        "the window goes full screen"
    );
    assert_eq!(stage_size(&app), app.window, "the stage takes it all");
    // People's tiles end above the controls, which show over its foot.
    super::change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            state.voice.participants.push(other);
        }
    });
    let (_, _, tiles, _) = crate::call::stage::stage(&app);
    assert!(tiles.len() > 1, "a few people");
    let foot = tiles
        .iter()
        .map(|tile| tile.y + tile.height)
        .fold(0.0, f32::max);
    assert!(
        foot <= app.window.height - 90.0,
        "{foot} is under the controls"
    );
    let _ = app.view();
    // Its chat, from the top right, beside the tiles: a Discord channel's.
    super::change(&mut app, |state| {
        let lounge = state.rooms.iter_mut().find(|room| room.id == "lounge");
        std::sync::Arc::make_mut(lounge.expect("Lounge")).network =
            backcord_core::network::Network::Discord;
    });
    let _ = app.update(Message::Side(crate::sidebar::Event::VoiceChat(true)));
    assert!(app.client.state().voice_chat, "its chat opened");
    let _ = app.view();
    assert!(theatre_shown(&app), "still full screen");
    assert_eq!(
        stage_size(&app).width,
        app.window.width - voice_chat_width(&app)
    );
    // Escape goes back, and the window with it.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!app.call.theatre);
    assert_eq!(app.call.screen, None);
    // The button again, then another channel, goes back too.
    let _ = app.update(Message::Call(Event::Theatre(true)));
    let _ = app.update(Message::Call(Event::Theatre(false)));
    assert!(!theatre_shown(&app));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    app.client
        .dispatch(backcord_core::application::Action::SelectRoom(
            "general".into(),
        ));
    let _ = app.update(Message::Nothing);
    assert!(!app.call.theatre, "left with the call's view");
    assert_eq!(app.call.screen, None);
}

/// Over the call full screen, its controls show while the pointer moves,
/// as in Discord's client: they go once it has been still a while (not
/// while a popup of theirs is open), come back as it moves again, and
/// their small arrow folds them away and brings them back.
#[test]
fn the_full_screen_calls_controls_show_while_the_pointer_moves() {
    use crate::app::Message;
    use crate::call::stage::{controls_awake, controls_away};
    use iced::{Settings, mouse};
    use iced_test::Simulator;
    use std::time::{Duration, Instant};
    let (mut app, _folder, _) = in_call();
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(controls_awake(&app), "they show as it goes full screen");
    // Still for a while, they go.
    let still = || Some(Instant::now() - Duration::from_secs(4));
    let _ = app.update(Message::Call(Event::Rest));
    assert!(controls_awake(&app), "not at once");
    app.call.stirred = still();
    let _ = app.update(Message::Call(Event::Rest));
    assert!(!controls_awake(&app), "gone once the pointer is still");
    assert!(controls_away(&app), "and the pointer with them");
    // The pointer moving over the call brings them back.
    let frame = app.shell.frame;
    interact(&mut app, |ui| {
        let at = Point::new(frame.width / 2.0, frame.height / 2.0);
        ui.point_at(at);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
            position: at,
        })]);
    });
    assert!(controls_awake(&app), "back as the pointer moves");
    // The arrow over the bar, at the bottom's middle, folds them away.
    let arrow = Point::new(frame.width / 2.0, frame.height - (8.0 + 52.0 + 16.0) - 12.0);
    let pressed = |app: &App| -> Vec<Message> {
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        ui.point_at(arrow);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position: arrow }),
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
        ui.into_messages().collect()
    };
    let messages = pressed(&app);
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Fold(true)))),
        "the arrow folds them"
    );
    for message in messages {
        let _ = app.update(message);
    }
    assert!(app.call.folded);
    // Folded, the arrow alone shows, at the bottom: it brings them back.
    let arrow = Point::new(frame.width / 2.0, frame.height - 16.0 - 12.0);
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.point_at(arrow);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::CursorMoved { position: arrow }),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
    let messages: Vec<Message> = ui.into_messages().collect();
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Fold(false)))),
        "pointing up, it unfolds them"
    );
    for message in messages {
        let _ = app.update(message);
    }
    assert!(!app.call.folded);
    // A popup of theirs open keeps them.
    app.call.popup = Some(Popup::Input);
    app.call.stirred = still();
    let resting = crate::call::stage::controls_resting;
    assert_eq!(resting(&app), None, "nothing to look for meanwhile");
    let _ = app.update(Message::Call(Event::Rest));
    assert!(app.call.stirred.is_some(), "kept while a popup is open");
    app.call.popup = None;
    // No message until it has been still long enough.
    assert!(resting(&app).is_some_and(crate::call::stage::rested));
    assert!(!crate::call::stage::rested(Instant::now()));
    app.call.on_controls = true;
    assert_eq!(resting(&app), None, "they stay under the pointer");
    app.call.on_controls = false;
    // The large tile full screen has them too.
    let _ = app.update(Message::Call(Event::Theatre(false)));
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    let _ = app.update(Message::Call(Event::Full(true)));
    assert!(crate::call::stage::controls_resting(&app).is_some());
}

/// Disable Video in someone's voice menu stops showing their camera and
/// asking the call for it, says Enable Video until it's chosen again, and
/// is kept for when the window opens again.
#[test]
fn someones_video_turns_off_from_their_menu_and_stays_off() {
    use crate::app::Message;
    let (mut app, folder, room) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    assert!(feed.shown_at().is_some(), "his camera is asked for");
    let choose = |app: &mut App, label: &str| {
        let _ = crate::call::update(
            app,
            Event::Person(room.clone(), "bob".into(), Point::new(400.0, 300.0)),
        );
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.as_ref().expect("Bob's voice menu");
        let at = menu
            .rows
            .iter()
            .position(|row| row.label == label)
            .unwrap_or_else(|| panic!("{label} offered"));
        let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    };
    choose(&mut app, "Disable Video");
    assert!(app.layout.voice.video_off_people.contains("bob"));
    assert_eq!(feed.shown_at(), None, "no longer asked for");
    assert!(!app.video.has("preview-bob"), "nor drawn");
    assert!(shows(&app, "Bob"), "his tile stays, with his picture");
    // Kept: a window opened again has it off.
    let again = super::start(&folder, true);
    assert!(again.layout.voice.video_off_people.contains("bob"));
    choose(&mut app, "Enable Video");
    assert!(!app.layout.voice.video_off_people.contains("bob"));
    assert!(feed.shown_at().is_some(), "asked for again");
}

/// Follow is in someone's voice menu too, ticked while following them.
#[test]
fn someones_voice_menu_offers_follow() {
    use crate::app::Message;
    use backcord_core::application::member_server;
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.discord_user = Some("30".into());
    let _ = app.sync();
    let lounge = "discord:10:12";
    let open = |app: &mut App| {
        let _ = crate::call::update(
            app,
            Event::Person(lounge.into(), "4".into(), Point::new(400.0, 300.0)),
        );
        let menu = app.win.menu.as_ref().expect("Dave's voice menu");
        menu.rows
            .iter()
            .position(|row| row.label == "Follow")
            .map(|at| (at, menu.rows[at].check))
    };
    let (at, check) = open(&mut app).expect("Follow offered");
    assert_eq!(check, crate::controls::Check::Box(false));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following.as_deref(), Some("4"));
    let (at, check) = open(&mut app).expect("Follow offered");
    assert_eq!(check, crate::controls::Check::Box(true));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following, None);
}

/// A DM's call goes over the whole screen too, its chat beside it from
/// the top right.
#[test]
fn a_dms_call_goes_full_screen_with_its_chat_beside_it() {
    use crate::app::Message;
    use crate::call::stage::{stage_size, theatre_chat, theatre_shown, voice_chat_width};
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        std::sync::Arc::make_mut(riley).capabilities.dm_calls = true;
    });
    app.client
        .dispatch(backcord_core::application::Action::Open("riley".into()));
    let _ = app.sync();
    // In Riley's call.
    super::change(&mut app, |state| {
        state.voice.room = Some("riley".into());
        state.voice.phase = backcord_core::voice::Phase::Connected;
    });
    assert!(crate::call::stage::voice_here(&app), "in Riley's call");
    assert!(
        crate::call::stage::theatre_room(&app),
        "the DM's call is here"
    );
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(theatre_shown(&app));
    assert_eq!(app.call.screen, Some((id, false)));
    assert_eq!(stage_size(&app), app.window);
    let _ = app.view();
    let _ = app.update(Message::Call(Event::TheatreChat(true)));
    assert!(theatre_chat(&app));
    assert_eq!(
        stage_size(&app).width,
        app.window.width - voice_chat_width(&app)
    );
    let _ = app.view();
    let _ = app.update(Message::Call(Event::Theatre(false)));
    assert!(!theatre_shown(&app) && !app.call.theatre_chat);
    assert_eq!(app.call.screen, None);
}

/// The microphone's menu has Fake Mute and the speaker's Fake Deafen, for
/// a Discord account: each ticked while on, and the call says it again.
#[test]
fn the_device_menus_fake_mute_and_deafen() {
    let (mut app, _folder) = preview();
    app.client.app.state.discord_user = Some("30".into());
    let _ = app.sync();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    assert!(shows(&app, "Fake Mute"));
    assert!(!shows(&app, "Fake Deafen"));
    let _ = crate::call::update(&mut app, Event::Fake(true, true));
    assert_eq!(backcord_core::discord::fake_voice(), (true, false));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Output));
    assert!(shows(&app, "Fake Deafen"));
    let _ = crate::call::update(&mut app, Event::Fake(false, true));
    assert_eq!(backcord_core::discord::fake_voice(), (true, true));
    let _ = crate::call::update(&mut app, Event::Fake(true, false));
    let _ = crate::call::update(&mut app, Event::Fake(false, false));
    assert_eq!(backcord_core::discord::fake_voice(), (false, false));
}

/// Room mode: its button shows once it's on; its square puts those not
/// placed in a row ahead, a face dragged is heard from where it's let go,
/// and both are kept.
#[test]
fn room_mode_places_people_where_they_are_dragged() {
    use crate::call::popups::room::RoomEvent;
    let (mut app, _folder, _room) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-room-bob".into();
        bob.person = "room-bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    app.layout.prefs.room_mode = Some(true);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Room));
    assert_eq!(app.call.popup, Some(Popup::Room));
    let (x, y) = app.layout.voice.room_places["room-bob"];
    assert!(x.abs() < 0.01 && y < 0.0, "alone, ahead in the middle");
    // Dragged to the square's left edge, halfway down.
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Take("room-bob".into())));
    let _ = crate::call::update(
        &mut app,
        Event::Room(RoomEvent::Move(Point::new(0.0, 124.0))),
    );
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Drop));
    let (x, y) = backcord_core::room::place("room-bob");
    assert!((x + 1.0).abs() < 0.01 && y.abs() < 0.01, "{x}, {y}");
    let (kept, _) = app.layout.voice.room_places["room-bob"];
    assert!((kept + 1.0).abs() < 0.01, "kept where it was let go");
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Reverb(40, true)));
    assert!((backcord_core::room::reverb() - 0.4).abs() < 0.01);
}

/// A Discord stage the call is on: its topic over the tiles, its speakers
/// as the tiles and its audience under them, a raised hand first, and for
/// its moderator Edit Topic, End Stage and Invite to Speak; invited to
/// speak, Accept and Decline.
#[test]
fn a_stage_shows_its_topic_speakers_and_audience() {
    use backcord_core::backcord_discord::ready::StageInstance;
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Town news".into(),
        }];
    });
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    let person =
        |id: &str, name: &str, local: bool, audience: bool, hand: bool| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local,
            muted: audience,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: false.into(),
            connected: true,
            problem: None,
            streaming: false,
            video: None,
            avatar: None,
            decoration: None,
            audience,
            requested_to_speak: hand.then_some(1),
        };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = vec![
            person("1", "Alice", true, false, false),
            person("2", "Bob", false, true, false),
            person("3", "Carol", false, true, true),
        ];
    });
    assert!(crate::call::stage::voice_here(&app));
    assert!(shows(&app, "Town news"));
    assert!(shows(&app, "Live stage · 1 speaking"));
    assert!(shows(&app, "Edit Topic") && shows(&app, "End Stage"));
    assert!(shows(&app, "Move to Audience"), "her own, as a speaker");
    assert!(shows(&app, "AUDIENCE — 2"));
    assert!(shows(&app, "Invite to Speak"));
    // The tiles are the speakers': Alice alone.
    let (slots, ..) = crate::call::stage::stage(&app);
    assert_eq!(slots.len(), 1);

    // Writing the topic in place.
    interact(&mut app, |ui| {
        ui.click("Edit Topic").expect("Edit Topic");
    });
    assert!(app.client.state().stage.editor.is_some());
    assert!(shows(&app, "Save"));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(app.client.state().stage.editor.is_none());

    // Invited to speak: Accept and Decline.
    super::change(&mut app, |state| {
        state.voice.participants[0].requested_to_speak = Some(1);
    });
    assert!(shows(&app, "You're invited to speak."));
    assert!(shows(&app, "Accept") && shows(&app, "Decline"));
}

/// Over a stage's audience, the requests waiting, its search and for a
/// moderator Allow requests to speak from @everyone, a raised hand saying
/// how new its person is; a moderator wears the Stage Moderator mark; the
/// channel list's card shows the live stage; Invite opens the stage's
/// invite dialog; and the first time in an audience, Welcome to Stages!
/// until Got it!.
#[test]
fn a_stages_audience_searches_counts_hands_and_welcomes() {
    use crate::call::stage_channel::{StageEvent, update};
    use backcord_core::backcord_discord::ready::StageInstance;
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Town news".into(),
        }];
    });
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    assert!(
        shows(&app, "Live Now") && shows(&app, "Listen In"),
        "the card"
    );
    let person =
        |id: &str, name: &str, local: bool, audience: bool, hand: bool| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local,
            muted: audience,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: false.into(),
            connected: true,
            problem: None,
            streaming: false,
            video: None,
            avatar: None,
            decoration: None,
            audience,
            requested_to_speak: hand.then_some(1),
        };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = vec![
            person("1", "Alice", true, false, false),
            person("2", "Bob", false, true, false),
            person("3", "Carol", false, true, true),
        ];
    });
    assert!(shows(&app, "1 request to speak pending"));
    assert!(shows(&app, "Allow requests to speak from @everyone"));
    assert!(shows(&app, "Member"), "Carol's raised hand, to a moderator");
    assert!(crate::call::stage_channel::moderates(&app, "1"));
    let alice = app.client.state().voice.participants[0].clone();
    assert!(
        crate::call::stage::person_marks(&app, &alice, false)
            .iter()
            .any(|(_, _, label)| *label == Some("Stage Moderator"))
    );
    // An error makes the bar taller, so it isn't cut off.
    let height = crate::call::stage_channel::height(&app);
    super::change(&mut app, |state| state.stage.error = Some("No".into()));
    assert!(crate::call::stage_channel::height(&app) > height);
    super::change(&mut app, |state| state.stage.error = None);
    let _ = update(&mut app, StageEvent::Search("bo".into()));
    assert!(shows(&app, "Bob") && !shows(&app, "Carol"));
    let _ = update(&mut app, StageEvent::Search("zed".into()));
    assert!(shows(&app, "No audience members matching \"zed\""));
    // Another stage starts without it.
    super::change(&mut app, |state| {
        state.voice.room = Some("discord:10:15".into());
    });
    assert_eq!(app.call.audience_search, "");
    super::change(&mut app, |state| state.voice.room = Some(room.into()));

    let _ = update(&mut app, StageEvent::InviteFriends);
    let _ = app.sync();
    assert!(shows(&app, "Invite friends to Stage"));
    assert!(shows(&app, "Or, send a Stage invite link to a friend"));
    app.client.dispatch(Action::CloseInvite);

    // In the audience for the first time.
    super::change(&mut app, |state| {
        state.voice.participants[0].audience = true;
    });
    assert!(shows(&app, "Welcome to Stages!"));
    interact(&mut app, |ui| {
        ui.click("Got it!").expect("Got it!");
    });
    assert!(app.layout.stage_welcomed);
    assert!(!shows(&app, "Welcome to Stages!"));
}

/// In a call, the account's card holds the call's dock over the account's
/// row, as Discord Phoenix's: one card in one edge, its microphone still
/// muting and its phone still hanging up.
#[test]
fn the_call_and_the_account_share_one_card_whose_buttons_still_work() {
    use crate::app::Message;
    let (mut app, _folder, _) = in_call();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let (width, room) = (WIDTH, ROOM);
    let (wide, _, rgba) = super::drawn(&mut card(&app));
    let scale = wide as f32 / width;
    let pixel = |x: f32, y: f32| {
        let at = (((y * scale) as usize) * wide as usize + (x * scale) as usize) * 4;
        rgba[at..at + 3].to_vec()
    };
    // The card's top, the first line down its middle that isn't the
    // window's ground; the dock's buttons are 12 px under its edge, the
    // account's row ends over the card's edge and its inset.
    let top = (0..(room * scale) as usize)
        .map(|y| y as f32 / scale)
        .find(|&y| pixel(150.0, y) != pixel(150.0, 0.0))
        .expect("the card");
    let dock = top + 1.0 + 12.0 + 16.0;
    let row = room - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    assert!(row - dock > 40.0, "the dock over the row: {dock} {row}");
    let theme = app.look().theme;
    let near = |drawn: Vec<u8>, want: iced::Color| {
        let close = |drawn: u8, want: f32| (drawn as f32 / 255.0 - want).abs() < 0.03;
        close(drawn[0], want.r) && close(drawn[1], want.g) && close(drawn[2], want.b)
    };
    // One edge round both, the raised ground inside it beside each.
    let edge = crate::account::seam(theme);
    for y in [dock, row] {
        assert!(
            near(pixel(8.0, y), edge),
            "the edge at {y}: {:?}",
            pixel(8.0, y)
        );
        assert!(near(pixel(12.0, y), theme.raised), "the ground at {y}");
    }
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    // The microphone, 148 px in, mutes and unmutes.
    let muted = app.client.state().voice.muted;
    for want in [!muted, muted] {
        for message in click(&app, Point::new(148.0, row)) {
            let _ = app.update(message);
        }
        let _ = app.sync();
        assert_eq!(app.client.state().voice.muted, want);
    }
    // The phone, the dock's last button, 12 px in from the card's end.
    let leave = click(&app, Point::new(width - 8.0 - 12.0 - 16.0, dock));
    assert!(
        leave
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Leave))),
        "hangs up"
    );
    for message in leave {
        let _ = app.update(message);
    }
    let _ = app.sync();
    assert!(!app.client.state().voice.active(), "left");
}

/// Themes' Flaming buttons (on as BACKCORD starts, off in the other
/// tests): the dock's and the account's buttons burn, their fire moving
/// only while moving pictures play and the window shows; muted and
/// a camera on still tell apart from rest, by their grounds; hovered, the
/// fire burns taller; and the buttons still press.
#[test]
fn flaming_buttons_burn_hold_still_and_keep_their_states() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The theme's own orange would pass for fire.
    super::green_rings(&mut app);
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    // Call Timer's clock ticks in the dock, still or not: off here.
    app.layout.prefs.call_timer = Some(false);
    app.layout.prefs.flaming_buttons = Some(true);
    assert_eq!(app.ctx().flames, Some(true), "on unless turned off, moving");
    app.shell.focused = false;
    assert_eq!(app.ctx().flames, Some(true), "out of focus too");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    assert_eq!(app.ctx().flames, Some(false), "unless Animate says so");
    app.shell.focused = true;
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert_eq!(app.ctx().flames, Some(false), "still without animations");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let drawn = |app: &App, at: Option<Point>| {
        let mut ui = card(app);
        if let Some(at) = at {
            ui.point_at(at);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
        }
        super::drawn(&mut ui)
    };
    // Bright fire's pixels: red, orange or yellow, little blue.
    let fiery = |pixel: &[u8]| pixel[0] > 180 && pixel[2] < 90 && pixel[0] >= pixel[1];
    let fire = |rgba: &[u8], rows: std::ops::Range<usize>, wide: usize| {
        rows.flat_map(|y| (0..wide).map(move |x| (y * wide + x) * 4))
            .filter(|&at| fiery(&rgba[at..at + 4]))
            .count()
    };
    let (wide, high, burning) = drawn(&app, None);
    let (wide, high) = (wide as usize, high as usize);
    let scale = wide as f32 / WIDTH;
    let all = fire(&burning, 0..high, wide);
    assert!(all > 400, "the buttons burn: {all}");
    // Moving, a later frame differs; still, it doesn't.
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_ne!(drawn(&app, None).2, burning, "the fire moves");
    app.shell.focused = false;
    let still = drawn(&app, None).2;
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(drawn(&app, None).2, still, "and holds still out of focus");
    app.layout.prefs.flaming_buttons = Some(false);
    let off = fire(&drawn(&app, None).2, 0..high, wide);
    assert!(off * 10 < all, "switched off, no fire: {off} {all}");
    app.layout.prefs.flaming_buttons = Some(true);

    // The account's row, and the microphone's half in it, as the card's
    // own test finds them.
    let row = ROOM - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    let mic = Point::new(148.0, row);
    // The mean colour of a box, in the card's units.
    let mean = |rgba: &[u8], x: std::ops::Range<f32>, y: std::ops::Range<f32>| {
        let mut sum = [0.0f32; 3];
        let mut count = 0.0;
        let px = |v: f32| (v * scale) as usize;
        for row in px(y.start)..px(y.end) {
            for column in px(x.start)..px(x.end) {
                let at = (row * wide + column) * 4;
                for channel in 0..3 {
                    sum[channel] += f32::from(rgba[at + channel]);
                }
                count += 1.0;
            }
        }
        sum.map(|channel| channel / count)
    };
    let mic_box = |rgba: &[u8]| mean(rgba, 134.0..166.0, row - 14.0..row + 14.0);
    let rest = mic_box(&still);
    super::change(&mut app, |state| state.voice.muted = true);
    let muted = mic_box(&drawn(&app, None).2);
    assert!(
        muted[0] - muted[1] > rest[0] - rest[1] + 25.0,
        "muted, its ground and icon red: {muted:?} {rest:?}"
    );
    super::change(&mut app, |state| state.voice.muted = false);
    // The dock's camera, its first wide button: amber while on.
    let camera = |app: &App| {
        let rgba = drawn(app, None).2;
        // The dock's buttons sit over the account's row and its edge.
        let foot = ROOM - crate::account::INSET - 1.0 - crate::account::ROW - 1.0 - 12.0;
        mean(&rgba, 24.0..34.0, foot - 24.0..foot - 8.0)
    };
    super::change(&mut app, |state| {
        state.voice.can_film = true;
        state.voice.camera_phase = voice::CameraPhase::Off;
    });
    let camera_off = camera(&app);
    super::change(&mut app, |state| {
        state.voice.camera_phase = voice::CameraPhase::On;
    });
    let camera_on = camera(&app);
    assert!(
        camera_on[1] > camera_off[1] + 8.0,
        "a camera on, its ground amber: {camera_on:?} {camera_off:?}"
    );

    // Hovered, the fire over the microphone burns taller.
    let above = |rgba: &[u8]| {
        let top = row - 16.0;
        let rows = ((top - 10.0) * scale) as usize..(top * scale) as usize;
        rows.flat_map(|y| {
            ((134.0 * scale) as usize..(183.0 * scale) as usize).map(move |x| (y * wide + x) * 4)
        })
        .filter(|&at| fiery(&rgba[at..at + 4]))
        .count()
    };
    let calm = above(&drawn(&app, None).2);
    let hovered = above(&drawn(&app, Some(mic)).2);
    assert!(hovered > calm, "taller under the pointer: {hovered} {calm}");

    // And the microphone still mutes.
    let mut ui = card(&app);
    ui.point_at(mic);
    let _ = ui.simulate(iced_test::simulator::click());
    let pressed: Vec<Message> = ui.into_messages().collect();
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, Message::Account(crate::account::Event::Mute))),
        "the microphone still mutes"
    );
}

/// Small tiles under a focused one: long and decorated names, the marks,
/// a stream's LIVE and its Watch Stream with the eye beside it all stay
/// inside their tiles, at any window size: a name too long is cut with "…"
/// and LIVE follows it whole.
#[test]
fn small_tiles_keep_names_and_badges_inside_them() {
    use iced_test::selector::Candidate;
    let (mut app, _folder, _) = in_call();
    let names = [
        "! masochista, whose name goes on and on",
        "\u{a9c1}\u{22b9} \u{1d4e8}\u{1d4d0}\u{1d4e2} \u{22b9}\u{a9c2} with a long tail",
        "\u{1f3a7} \u{1f3b8} BKDR RADIO and all its friends",
    ];
    super::change(&mut app, |state| {
        for (index, name) in names.iter().enumerate() {
            let mut other = state.voice.participants[0].clone();
            other.id = format!("preview-tile-{index}");
            other.person = format!("tile-{index}");
            other.user = (*name).into();
            other.local = false;
            other.muted = index == 2;
            other.deafened = index == 2;
            other.streaming = index == 0;
            state.voice.participants.push(other);
        }
    });
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    let tile_id = iced::widget::Id::new(backcord_iced_kit::tile::TILE);
    for (width, height) in [(1120.0, 760.0), (900.0, 600.0), (760.0, 560.0)] {
        app.shell.frame = Size::new(width, height);
        crate::window_bar::fit_window(&mut app);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (mut tiles, mut texts) = (Vec::new(), Vec::new());
        let _ = ui.find(|candidate: Candidate<'_>| {
            match candidate {
                Candidate::Container {
                    id: Some(id),
                    bounds,
                    ..
                } if *id == tile_id => tiles.push(bounds),
                Candidate::Text {
                    content,
                    bounds,
                    visible_bounds: Some(_),
                    ..
                } => texts.push((content.to_owned(), bounds)),
                _ => {}
            }
            None::<()>
        });
        let small = tiles.iter().filter(|tile| tile.height < 160.0).count();
        assert!(
            small >= 3,
            "small tiles under the focused one at {width}: {tiles:?}"
        );
        let tile_of = |bounds: &Rectangle| {
            tiles
                .iter()
                .find(|tile| tile.contains(bounds.center()))
                .copied()
        };
        let mut cut = 0;
        for (words, bounds) in &texts {
            let Some(tile) = tile_of(bounds) else {
                continue;
            };
            assert!(
                bounds.x >= tile.x - 0.5
                    && bounds.y >= tile.y - 0.5
                    && bounds.x + bounds.width <= tile.x + tile.width + 0.5
                    && bounds.y + bounds.height <= tile.y + tile.height + 0.5,
                "{words:?} inside its tile at {width}: {bounds:?} in {tile:?}"
            );
            cut += usize::from(words.ends_with('\u{2026}'));
            if words.starts_with("Watch") {
                // The eye, a glass button 10 px after it, fits too.
                assert!(
                    bounds.x + bounds.width + 10.0 + backcord_iced_kit::tile::BUTTON
                        <= tile.x + tile.width,
                    "Watch Stream leaves its eye room at {width}: {bounds:?} in {tile:?}"
                );
                // And it stays above the name's chip at the tile's foot.
                let chip = texts
                    .iter()
                    .filter(|(words, other)| words == "LIVE" && tile.contains(other.center()))
                    .map(|(_, other)| *other)
                    .next()
                    .expect("the stream's LIVE");
                assert!(
                    bounds.y + bounds.height <= chip.y,
                    "Watch Stream above the chip at {width}: {bounds:?} {chip:?}"
                );
            }
        }
        assert!(cut > 0, "the long names cut at {width}");
        // LIVE is whole, after its streamer's name and not over it.
        let live: Vec<_> = texts.iter().filter(|(words, _)| words == "LIVE").collect();
        assert!(!live.is_empty(), "the stream's LIVE at {width}");
        for (_, badge) in live {
            let tile = tile_of(badge).expect("in a tile");
            let name = texts
                .iter()
                .filter(|(words, bounds)| {
                    words.starts_with("! masochista")
                        && tile.contains(bounds.center())
                        && (bounds.center_y() - badge.center_y()).abs() < 8.0
                })
                .map(|(_, bounds)| *bounds)
                .next()
                .expect("its streamer's name beside it");
            assert!(
                badge.x >= name.x + name.width - 0.5,
                "LIVE after the name at {width}: {badge:?} {name:?}"
            );
        }
    }
}

/// As Phoenix's: with nothing large, every tile, a stream's too, is the
/// same 16:9 size in an even grid filling the stage; a stream begun with
/// the eye stays in its tile until a click makes it large, and one begun
/// with Watch Stream starts large.
#[test]
fn the_tiles_are_an_even_grid_until_one_is_clicked() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let first = state.voice.participants[0].clone();
        state.voice.participants.truncate(1);
        for index in 0..7 {
            let mut other = first.clone();
            other.id = format!("grid-{index}");
            other.person = format!("grid-{index}");
            other.user = format!("Grid {index}");
            other.local = false;
            other.streaming = index == 0;
            state.voice.participants.push(other);
        }
        state.voice.watching.push(voice::Watching {
            user: "grid-0".into(),
            name: "Grid 0".into(),
            opening: false,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
        });
    });
    assert_eq!(app.call.focus, None, "a stream watched isn't made large");
    let (slots, focused, tiles, _) = crate::call::stage::stage(&app);
    assert_eq!((slots.len(), focused), (9, None));
    let first = tiles[0];
    for tile in &tiles {
        assert!(
            (tile.width - first.width).abs() <= 1.0 && (tile.height - first.height).abs() <= 1.0,
            "one size: {tiles:?}"
        );
    }
    assert!((first.height / first.width - 0.5625).abs() < 0.01, "16:9");
    let stage = crate::call::stage::stage_size(&app);
    let left = tiles.iter().map(|tile| tile.x).fold(f32::MAX, f32::min);
    let right = tiles
        .iter()
        .map(|tile| tile.x + tile.width)
        .fold(0.0, f32::max);
    let top = tiles.iter().map(|tile| tile.y).fold(f32::MAX, f32::min);
    let bottom = tiles
        .iter()
        .map(|tile| tile.y + tile.height)
        .fold(0.0, f32::max);
    assert!(
        (left - (stage.width - right)).abs() <= 1.0,
        "centred across"
    );
    assert!(
        (top - (stage.height - bottom)).abs() <= 1.0,
        "centred down: {tiles:?} in {stage:?}"
    );
    assert!(
        left <= backcord_iced_kit::style::GLOW_REACH + 1.0
            || top <= backcord_iced_kit::style::GLOW_REACH + 1.0,
        "filling the width or the height: {tiles:?} in {stage:?}"
    );
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    let (_, focused, large, _) = crate::call::stage::stage(&app);
    assert_eq!(focused, Some(0));
    assert!(large[0].width > large[1].width, "a click makes it large");
    // Watch Stream on one watched already shows it large.
    let _ = crate::call::update(&mut app, Event::Focus(None));
    let _ = crate::call::update(&mut app, Event::WatchOnly("grid-0".into()));
    let large = Some(crate::call::Focus::Stream("grid-0".into()));
    assert_eq!(app.call.focus, large);
    // And on one not watched yet, once it's watched.
    let _ = crate::call::update(&mut app, Event::Focus(None));
    super::change(&mut app, |state| state.voice.watching.clear());
    let _ = crate::call::update(&mut app, Event::WatchOnly("grid-0".into()));
    super::change(&mut app, |state| {
        state.voice.watching.push(voice::Watching {
            user: "grid-0".into(),
            name: "Grid 0".into(),
            opening: true,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
        });
    });
    assert_eq!(app.call.focus, large, "Watch Stream starts it large");
}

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

/// While this account streams, the dock's share button stops the stream
/// at a press, as Discord's does, opening neither the call nor a menu.
#[test]
fn the_docks_share_button_stops_a_stream_at_a_press() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
        });
    });
    let frame = app.shell.frame;
    let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
    // The dock's line for the stream, in the sidebar; its row of buttons
    // is 12 px under it, 32 px tall.
    let mut line = None;
    let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        if let iced_test::selector::Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == "Your screen"
            && bounds.x < 400.0
        {
            line = Some(bounds);
        }
        None::<()>
    });
    let line = line.expect("the stream's line in the dock");
    let row = line.y + line.height + 12.0 + 16.0;
    let mut x = 4.0;
    while x < 400.0 {
        ui.point_at(Point::new(x, row));
        let _ = ui.simulate(iced_test::simulator::click());
        x += 6.0;
    }
    let pressed: Vec<crate::app::Message> = ui.into_messages().collect();
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, crate::app::Message::Call(Event::StopSharing))),
        "a button stops the stream"
    );
    assert!(
        !pressed.iter().any(|message| matches!(
            message,
            crate::app::Message::Call(Event::Open(Popup::Share) | Event::OpenCall)
        )),
        "and none opens the share menu or the call"
    );
}

/// The call's picture in the corner, while its panel is left, has its
/// corners cut round as the call's tiles have theirs, on the chat's
/// ground under it.
#[test]
fn the_corners_picture_is_cut_round_as_the_tiles_are() {
    let _corners = super::CORNERS_LOCK.lock();
    let (mut app, _folder) = preview();
    // Joined from the list, the window stays on the text channel.
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let behind = backcord_iced_kit::theme::rgb(app.theme_solid.chat).to_be_bytes();
    let behind = [behind[1], behind[2], behind[3]];
    for percent in [100, 200] {
        backcord_iced_kit::renderer::set_corners(percent);
        let at = crate::call::corner::placed(&app);
        let corner = crate::call::corner::corner_view(&app).expect("the corner's picture");
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
        // Drawn again once the camera's first picture has faded in.
        let _ = super::drawn(&mut ui);
        std::thread::sleep(
            backcord_iced_kit::widgets::tile_motion::VIDEO_FADE
                + std::time::Duration::from_millis(30),
        );
        let (width, _height, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / app.window.width;
        let pixel = |x: f32, y: f32| {
            let at = (((y * scale) as usize) * width as usize + (x * scale) as usize) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        assert_eq!(
            pixel(at.x + at.width / 2.0, at.y + at.height / 2.0),
            [255, 255, 255],
            "{percent}%: the picture in the middle"
        );
        assert_eq!(
            pixel(at.x + 0.5, at.y + 0.5),
            behind,
            "{percent}%: the chat's ground past the top left corner's arc"
        );
        assert_eq!(
            pixel(at.x + at.width - 0.5, at.y + 0.5),
            behind,
            "{percent}%: past the top right one"
        );
    }
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

/// A camera zoomed with the wheel keeps its detail in the corner: its
/// frames are made as they come, not at the corner's size and enlarged;
/// and a press on the corner still opens the call (or moves the corner)
/// rather than dragging the zoomed picture.
#[test]
fn a_zoomed_camera_in_the_corner_stays_sharp_and_opens_the_call() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let _ = crate::call::stage::frames_found(&mut app, None);
    let small = feed.size_for(1280, 720).expect("made for the corner");
    assert!(small.0 < 1280, "made at the corner's size: {small:?}");

    app.video.zoom_to("preview-bob", 3.0, (0.0, 0.0));
    let _ = crate::call::stage::frames_found(&mut app, None);
    assert_eq!(feed.size_for(1280, 720), Some((1280, 720)), "as it comes");

    let at = crate::call::corner::placed(&app);
    let corner = crate::call::corner::corner_view(&app).expect("the corner's picture");
    let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
    ui.point_at(Point::new(at.center_x(), at.center_y()));
    ui.simulate([
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        )),
    ]);
    let clicked = ui
        .into_messages()
        .filter(|message| matches!(message, crate::app::Message::Call(Event::Dropped)))
        .count();
    assert_eq!(clicked, 1, "the press goes to the corner, zoomed too");

    app.video.zoom_to("preview-bob", 1.0, (0.0, 0.0));
    let _ = crate::call::stage::frames_found(&mut app, None);
    assert_eq!(
        feed.size_for(1280, 720),
        Some(small),
        "back at the corner's size"
    );
}

/// The corner picture follows the pointer as it's drawn: a drag of a
/// hundred moves asks for one view as it begins and one as it ends, and it
/// stays where it's let go, inside the window.
#[test]
fn dragging_the_corner_picture_builds_no_view_for_each_move() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let _ = crate::call::stage::frames_found(&mut app, None);
    let drag = |app: &mut crate::app::App, by: iced::Vector| {
        let from = crate::call::corner::placed(app).center();
        let messages: Vec<_> = {
            let corner = crate::call::corner::corner_view(app).expect("the corner's picture");
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
            ui.point_at(from);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Left,
            ))]);
            for step in 1..=100_u8 {
                let position = from + by * (f32::from(step) / 100.0);
                ui.point_at(position);
                ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position,
                })]);
            }
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            ))]);
            ui.into_messages().collect()
        };
        assert!(
            matches!(
                messages[..],
                [
                    crate::app::Message::Call(Event::Carried),
                    crate::app::Message::Call(Event::Dropped)
                ]
            ),
            "{} messages",
            messages.len()
        );
        for message in messages {
            let _ = app.update(message);
        }
    };
    let before = crate::call::corner::placed(&app);
    drag(&mut app, iced::Vector::new(-60.0, 80.0));
    let after = crate::call::corner::placed(&app);
    let moved = after.position() - before.position();
    assert!(
        (moved.x + 60.0).abs() < 0.01 && (moved.y - 80.0).abs() < 0.01,
        "{moved:?}"
    );
    // Pulled far past the window's corner, it stops inside it.
    drag(&mut app, iced::Vector::new(5000.0, -5000.0));
    let back = crate::call::corner::placed(&app);
    assert!(
        (back.x - before.x).abs() < 0.01 && (back.y - before.y).abs() < 0.01,
        "{back:?}"
    );
}

/// Someone without a camera has their tile in the colour their avatar
/// makes as a whole, as Discord's Phoenix client draws it, worked out once
/// and kept with the avatar's picture; the theme's ground before it comes.
/// Their name sits on dark glass over it.
#[test]
fn a_tile_without_a_camera_takes_its_colour_from_the_avatar() {
    use backcord_core::chat::{Picture, Pixels};
    use iced_test::{Simulator, selector::Candidate};
    let (mut app, _folder, _) = in_call();
    let url = "https://cdn.discordapp.com/avatars/1/beige.png?size=64";
    super::change(&mut app, |state| {
        let person = &mut state.voice.participants[0];
        person.avatar = Some(url.into());
        person.video = None;
    });
    let raised = app.theme.raised;
    assert_eq!(
        crate::call::lights::avatar_ground(app.ctx(), Some(url)),
        raised
    );
    assert_eq!(crate::call::lights::avatar_ground(app.ctx(), None), raised);
    // Mostly beige with a little red: the beige most of it is.
    let rgba: Vec<u8> = (0..64 * 64)
        .flat_map(|at| {
            if at % 4 == 0 {
                [220, 20, 20, 255]
            } else {
                [0x8e, 0x7a, 0x6a, 255]
            }
        })
        .collect();
    let picture = std::sync::Arc::new(Picture {
        width: 64,
        height: 64,
        rgba: Pixels::new(64, 64, rgba),
        animation: None,
    });
    super::change(&mut app, |state| {
        state.pictures.insert(url.into(), picture.clone());
    });
    let beige = iced::Color::from_rgb8(0x8e, 0x7a, 0x6a);
    assert!(
        app.win.pictures.grounds.borrow().is_empty(),
        "not yet asked"
    );
    // The stage drawn asks for it, once.
    let ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    drop(ui);
    assert!(
        !app.win.pictures.grounds.borrow().is_empty(),
        "the tile asked"
    );
    assert_eq!(
        crate::call::lights::avatar_ground(app.ctx(), Some(url)),
        beige
    );
    // With no profile theme, the tile is that colour, plain, as Phoenix's;
    // a profile's own colour, once its profile has come, wins over the
    // avatar's, and a profile theme runs its two colours down the tile.
    let id = app.client.state().voice.participants[0].person.clone();
    assert_eq!(crate::call::stage::tile_ground(&app, &id, Some(url)), beige);
    super::change(&mut app, |state| {
        state.profile_accents.insert(id.clone(), 0x0080_1010);
    });
    assert_eq!(
        crate::call::stage::tile_ground(&app, &id, Some(url)),
        crate::style::hex(0x0080_1010)
    );
    super::change(&mut app, |state| {
        state.profile_accents.clear();
    });
    // The name still shows over it.
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let name = app.client.state().voice.participants[0].user.clone();
    let mut named = false;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = candidate {
            named |= content == name;
        }
        None::<()>
    });
    assert!(named, "their name on the tile");
    drop(ui);
    // The picture let go of, its colour goes with it.
    drop(picture);
    super::change(&mut app, |state| {
        state.pictures.remove(url);
    });
    app.win.pictures.prune();
    assert!(app.win.pictures.grounds.borrow().is_empty(), "let go of");
}

/// A tile's muted and deafened marks are as the voice channel's list's:
/// light grey where the person set them, red where a server's moderator
/// did, which wins when both did, each named in its tooltip as Discord's.
#[test]
fn a_tile_tells_a_server_mute_from_ones_own() {
    use crate::pictures::Icon;
    let (mut app, _folder, _) = in_call();
    let set = |app: &mut App, muted, server_muted, deafened, server_deafened| {
        super::change(app, |state| {
            let person = &mut state.voice.participants[0];
            person.muted = muted;
            person.server_muted = server_muted;
            person.deafened = deafened;
            person.server_deafened = server_deafened;
        });
        let person = app.client.state().voice.participants[0].clone();
        crate::call::stage::person_marks(app, &person, false)
            .into_iter()
            .filter(|(icon, ..)| matches!(icon, Icon::MicOff | Icon::HeadphoneOff))
            .collect::<Vec<_>>()
    };
    let (grey, red) = (crate::tile::MARK, app.theme.danger);
    assert_eq!(set(&mut app, false, false, false, false), []);
    assert_eq!(
        set(&mut app, true, false, true, false),
        [
            (Icon::MicOff, grey, Some("Muted")),
            (Icon::HeadphoneOff, grey, Some("Deafened"))
        ],
        "self_mute and self_deaf"
    );
    assert_eq!(
        set(&mut app, true, true, true, true),
        [
            (Icon::MicOff, red, Some("Server Muted")),
            (Icon::HeadphoneOff, red, Some("Server Deafened"))
        ],
        "mute and deaf win over their own"
    );
    assert_eq!(
        set(&mut app, true, false, true, true),
        [
            (Icon::MicOff, grey, Some("Muted")),
            (Icon::HeadphoneOff, red, Some("Server Deafened"))
        ]
    );
}

/// Phoenix's foot of a tile: the name in a pill with the person's marks
/// before it (a phone while they're only on mobile), what they play in a
/// pill beside it. Someone whose fetched profile has a theme gets its
/// colours.
#[test]
fn a_tile_shows_marks_name_and_game_in_pills() {
    use backcord_core::chat::{Activity, ActivityKind};
    let (mut app, _folder, _) = in_call();
    // Someone else: the preview's call has only this account. Their own
    // id, as where people are online is the process's: under this
    // account's, the tests drawing the preview's call beside this one
    // would show the phone too.
    let at = 0;
    super::change(&mut app, |state| {
        let person = &mut state.voice.participants[at];
        person.local = false;
        person.id = "discord:7700000000000000042".into();
    });
    let id = app.client.state().voice.participants[at].id.clone();
    let user = backcord_core::application::network_id(&id).to_owned();
    backcord_core::platforms::learn(
        &user,
        &serde_json::json!({"client_status": {"mobile": "online"}}),
    );
    let game = Activity {
        kind: ActivityKind::Playing,
        name: "Grand Theft Auto VI".into(),
        details: None,
        state: None,
        party: None,
        party_id: None,
        application_id: None,
        start: None,
        end: None,
        large_image: None,
        large_text: None,
        small_image: None,
        small_text: None,
        url: None,
        link: None,
        emoji: None,
        buttons: Default::default(),
        session_id: None,
        joinable: false,
    };
    super::change(&mut app, |state| {
        state.voice.participants[at].video = None;
        state.voice.participants[at].muted = true;
        let person = state.voice.participants[at].clone();
        state.friends.push(backcord_core::chat::Friend {
            id: person.id.clone(),
            name: person.user.clone(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: std::sync::Arc::from([game.clone()]),
            since: None,
        });
        state
            .profile_themes
            .insert(person.id, [0x44_10_07, 0x06_01_00]);
    });
    let person = app.client.state().voice.participants[at].clone();
    assert_eq!(
        crate::call::stage::game(&app, &person).map(|game| &*game.name),
        Some("Grand Theft Auto VI")
    );
    assert_eq!(
        crate::call::stage::profile_theme(&app, &person.id),
        Some([0x44_10_07, 0x06_01_00])
    );
    assert_eq!(
        crate::call::stage::platform_mark(&id),
        Some(crate::pictures::Icon::Smartphone)
    );
    assert!(super::shows(&app, "Grand Theft Auto VI"), "the game's pill");
    assert!(super::shows(&app, &person.user), "the name's pill");
    backcord_core::platforms::set(&user, Default::default());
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

/// A watched stream's tile says when its streamer minimised the app and
/// when its picture comes much smaller than it was; under the pointer, its
/// size, frame rate and codec, as the details measure them.
#[test]
fn a_watched_streams_tile_says_how_it_comes() {
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        let mut other = state.voice.participants[0].clone();
        other.id = "bob".into();
        other.person = "bob".into();
        other.user = "Bob".into();
        other.local = false;
        other.streaming = true;
        state.voice.participants.push(other);
        state.voice.watching.push(voice::Watching {
            user: "bob".into(),
            name: "Bob".into(),
            opening: false,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
        });
    });
    let link = |height: u32| {
        voice::Link::new(move || voice::LinkStats {
            incoming: vec![voice::IncomingVideo {
                user: "bob".into(),
                stream: true,
                width: height * 16 / 9,
                height,
                fps: 30,
                kbps: 2000,
                decoded: None,
                inbound: Some(backcord_core::backcord_discord::inbound::InboundStats {
                    codec: "H264".into(),
                    ..Default::default()
                }),
            }],
            ..Default::default()
        })
    };
    app.client.app.state.voice.link = Some(link(1080));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(!shows(&app, "Reduced quality"));
    app.client.app.state.voice.link = Some(link(720));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(shows(&app, "Reduced quality"), "from 1080 to 720 lines");
    change(&mut app, |state| state.voice.watching[0].paused = true);
    assert!(shows(&app, "Bob minimised the app"));
    let (slots, _, _, _) = crate::call::stage::stage(&app);
    let place = slots
        .iter()
        .position(|slot| matches!(slot, crate::call::stage::Slot::Stream(_)))
        .expect("the stream's tile");
    assert!(!shows(&app, "1280×720 · 30 FPS · H264"));
    let _ = crate::call::update(&mut app, Event::Point(place, true));
    assert!(shows(&app, "1280×720 · 30 FPS · H264"));
    // Their next stream starts at 720 lines: that's all it ever was.
    let _ = crate::call::update(&mut app, Event::Point(place, false));
    let again = app.client.state().voice.watching[0].clone();
    change(&mut app, |state| state.voice.watching.clear());
    change(&mut app, |state| state.voice.watching.push(again));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(!shows(&app, "Reduced quality"));
}

/// The tile under the pointer goes with whoever it was, and never says the
/// pointer left it: the call's details aren't read for it any longer.
#[test]
fn a_tile_gone_from_under_the_pointer_is_let_go() {
    let (mut app, _folder, _) = in_call();
    let (slots, ..) = crate::call::stage::stage(&app);
    let _ = crate::call::update(&mut app, Event::Point(slots.len(), true));
    assert!(app.call.pointed.is_some());
    let _ = app.sync();
    assert_eq!(app.call.pointed, None);
}

/// This account's live screen says when the network's estimate holds it
/// back, and when it's encoded on the CPU though the GPU's encoder is
/// chosen.
#[test]
fn a_live_screen_says_what_holds_it_back() {
    use crate::call::details::{NETWORK_REDUCING, NO_HARDWARE, sending_info};
    let (mut app, _folder, _) = in_call();
    let stream = |engine: &str, estimate| voice::StreamStats {
        engine: engine.into(),
        codec: "H264".into(),
        width: 1920,
        height: 1080,
        fps: 60,
        target_kbps: 4000,
        pacing: Some(voice::Pacing {
            target_kbps: 4000,
            estimate_kbps: Some(estimate),
            ..voice::Pacing::default()
        }),
        ..Default::default()
    };
    let shown = |app: &mut App, stream| {
        app.call.details.stats = Some(voice::LinkStats {
            stream: Some(stream),
            ..Default::default()
        });
        sending_info(app).unwrap()
    };
    let (said, notices) = shown(&mut app, stream("h264_nvenc", 6000));
    assert_eq!(said, "1920×1080 · 60 FPS · H264");
    assert!(notices.is_empty());
    assert_eq!(
        shown(&mut app, stream("h264_nvenc", 2000)).1,
        [NETWORK_REDUCING]
    );
    assert_eq!(shown(&mut app, stream("x264", 6000)).1, [NO_HARDWARE]);
    app.layout.voice.gpu_encoding = Some(false);
    assert!(
        shown(&mut app, stream("x264", 6000)).1.is_empty(),
        "the CPU, as chosen"
    );
}

/// Clipping on and a stream watched, the call offers Save Clip with
/// Discord's keybind in its tooltip; Save Clip asks the call for a clip
/// in the clips' folder, and what became of it shows under the call, with
/// Share Clip, until dismissed. Off, nothing is offered.
#[test]
fn save_clip_is_offered_while_clipping_and_tells_of_the_clip() {
    use backcord_core::voice::ClipNote;
    let (mut app, folder, _) = in_call();
    let watched = voice::Watching {
        user: "preview-bob".into(),
        name: "Bob".into(),
        opening: false,
        frames: None,
        viewers: Vec::new(),
        quality: None,
        paused: false,
    };
    change(&mut app, move |state| state.voice.watching.push(watched));
    assert!(!crate::clips::can_clip(app.ctx()), "off by default");
    app.layout.clips.enabled = true;
    app.layout.clips.folder = Some(folder.path().join("clips"));
    assert!(crate::clips::can_clip(app.ctx()));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Save));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Screenshot));
    let path = folder.path().join("clips").join("Clip.mp4");
    let note = 9_000_001;
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Saved(note, path));
    });
    assert!(shows(&app, "Clip saved"));
    assert!(shows(&app, "Share Clip"));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Dismiss(
        note,
    )));
    assert!(!shows(&app, "Clip saved"), "dismissed");
    let failed = folder.path().join("clips").join("Clip.mp4");
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Failed(
            note + 1,
            "Stream to Start Clipping".into(),
            failed,
        ));
    });
    assert!(shows(&app, "Unable to save clip"));
    assert!(shows(&app, "Stream to Start Clipping"));
    // A screenshot's notes say so, and its still can be shared.
    let still = folder.path().join("clips").join("Screenshot.png");
    let shot = note + 2;
    let saved = still.clone();
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Saved(shot, saved));
    });
    assert!(shows(&app, "Screenshot saved"));
    assert!(shows(&app, "Share Screenshot"));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Dismiss(
        shot,
    )));
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Failed(
            shot + 1,
            "Nothing to clip yet".into(),
            still,
        ));
    });
    assert!(shows(&app, "Unable to save screenshot"));
}

/// The game overlay is off until Settings turn it on; then it opens with
/// the call, transparent and above the others, shows who's in it, hides
/// and shows again with Toggle Overlay, lets the pointer on with Toggle
/// Overlay Lock, and closes as the call ends.
#[test]
fn the_overlay_is_off_until_turned_on_and_follows_the_call() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, _) = in_call();
    let _ = app.sync();
    assert!(app.overlay.id.is_none(), "off by default");
    app.layout.overlay.enabled = true;
    let _ = app.sync();
    let id = app.overlay.id.expect("open with the call");
    assert_ne!(Some(id), app.shell.window);
    assert_eq!(app.title(id), "BACKCORD Overlay");
    let ground = app
        .window_style(&crate::overlay::theme(&app))
        .background_color;
    assert_eq!(ground.a, 0.0, "transparent");
    let name = app.client.state().voice.participants[0].user.clone();
    let view = |app: &App| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 460.0),
            app.view_of(id),
        );
        (
            ui.find(name.as_str()).is_ok(),
            ui.find("Overlay unlocked").is_ok(),
        )
    };
    assert_eq!(view(&app), (true, false), "who's in the call, locked");
    let told = |app: &mut App, told: Told| {
        let count = app.keybinds.count;
        let _ = app.update(crate::app::Message::Keybinds(count, told));
    };
    told(&mut app, Told::Toggled(Bind::ToggleOverlay));
    assert!(app.overlay.hidden);
    assert_eq!(view(&app), (false, false), "hidden");
    told(&mut app, Told::Toggled(Bind::ToggleOverlay));
    told(&mut app, Told::Toggled(Bind::ToggleOverlayLock));
    assert!(!app.overlay.locked);
    assert_eq!(view(&app), (true, true), "unlocked");
    // A notification's time running out closes it alone, also after the
    // overlay opened again, as a new corner opens it.
    let _ = crate::overlay::noted(&mut app, "Old note", "first");
    let _ = crate::overlay::reopen(&mut app);
    let again = app.overlay.id.expect("open again");
    let _ = crate::overlay::noted(&mut app, "New note", "second");
    let _ = app.update(crate::app::Message::Overlay(crate::overlay::Event::Expire(
        1,
    )));
    let stays = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(300.0, 460.0),
        app.view_of(again),
    )
    .find("New note")
    .is_ok();
    assert!(stays, "the new note stays");
    let _ = crate::call::update(&mut app, Event::Leave);
    let _ = app.sync();
    assert!(app.overlay.id.is_none(), "closed with the call");
}

/// A quest completed shows on the overlay only where Questify notifies of
/// it, not where it only plays its sound.
#[test]
fn the_overlay_leaves_out_a_quest_told_by_its_sound_alone() {
    use backcord_core::chat::{Alert, OwnNotice};
    let (mut app, _folder, _) = in_call();
    app.layout.overlay.enabled = true;
    let _ = app.sync();
    let id = app.overlay.id.expect("open with the call");
    app.layout.prefs.questify_settings.sounds[0] = None;
    for notify in [false, true] {
        app.layout.prefs.questify_settings.notify[0] = notify;
        let _ = app.alert(Alert {
            room: String::new(),
            title: "Quest Completed!".into(),
            body: "A quest".into(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(OwnNotice::QuestCompleted),
            english_body: false,
        });
        let shown = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 460.0),
            app.view_of(id),
        )
        .find("Quest Completed!")
        .is_ok();
        assert_eq!(shown, notify);
    }
}

/// An Activity going on in a voice channel shows under it, by its name
/// once Discord has given it (until then, as An Activity) and how many are
/// in it, with Join Activity, which opens the channel in Discord.
#[test]
fn an_activity_in_a_voice_channel_shows_under_it() {
    let (mut app, _folder, room) = in_call();
    assert!(!shows(&app, "Join Activity"));
    change(&mut app, move |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|found| found.id == room)
            .unwrap();
        std::sync::Arc::make_mut(lounge).voice_activities =
            vec![backcord_core::chat::VoiceActivity {
                instance: "i-1-gc-lounge".into(),
                id: "".into(),
                application: "1400000000000000960".into(),
                users: vec!["bob".into(), "carol".into()],
            }];
    });
    assert!(shows(&app, "An Activity (2)"));
    assert!(shows(&app, "Join Activity"));
}

/// A speaking tile glows round its edge in neon whether it is one plain
/// colour or runs down a profile theme's two.
#[test]
fn a_themed_tile_glows_as_a_plain_one_does() {
    let (mut app, _folder, _) = in_call();
    let person = app.client.state().voice.participants[0].person.clone();
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui).2
    };
    let speaking = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            let first = &mut state.voice.participants[0];
            first.speaking = speaking.into();
            first.muted = false;
            first.connected = true;
            first.video = None;
        });
    };
    // How many pixels speaking changes: the ring and its glow.
    let glowing = |app: &mut App| {
        speaking(app, false);
        let quiet = draw(app);
        speaking(app, true);
        let loud = draw(app);
        quiet
            .chunks(4)
            .zip(loud.chunks(4))
            .filter(|(quiet, loud)| quiet != loud)
            .count()
    };
    let plain = glowing(&mut app);
    super::change(&mut app, |state| {
        state
            .profile_themes
            .insert(person.clone(), [0x00fe_2600, 0x0000_0000]);
    });
    let themed = glowing(&mut app);
    assert!(plain > 0, "the plain tile changes as they speak");
    assert!(
        themed * 10 >= plain * 9,
        "the themed tile glows as the plain one: {themed} pixels against {plain}"
    );
}

/// Someone who starts or stops speaking shows on their tile and their row
/// in the view already built: a redraw is all it takes. Only what's made
/// from who speaks asks for the view again. The one test that turns lights,
/// as what they ask for is kept for the whole process.
#[test]
fn who_speaks_shows_with_only_a_redraw() {
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    // Their row is there at once: gliding in, it wouldn't be drawn yet.
    crate::widgets::motion::set_reduce_motion(true);
    super::change(&mut app, |state| {
        let you = &mut state.voice.participants[0];
        you.speaking = false.into();
        you.muted = false;
        you.connected = true;
        you.video = None;
        let person = backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        };
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![person];
    });
    crate::widgets::motion::set_reduce_motion(false);
    let light = app.client.state().voice.participants[0].speaking.clone();
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (width, height, quiet) = super::drawn(&mut ui);
    voice::changed();
    voice::turn([(&light, true)]);
    assert_eq!(voice::changed(), voice::Asks::Redraw);
    let (_, _, loud) = super::drawn(&mut ui);
    // How many pixels changed over the account's card, in the channel list
    // and on the stage; the picture is twice the window's size.
    let foot = height - 2 * 140;
    let changed = |from: u32, to: u32| {
        (0..foot)
            .flat_map(|y| (from..to).map(move |x| ((y * width + x) * 4) as usize))
            .filter(|at| quiet[*at..at + 4] != loud[*at..at + 4])
            .count()
    };
    assert!(changed(0, 2 * 300) > 50, "their row in the channel list");
    assert!(changed(2 * 450, width) > 500, "their tile on the stage");
    drop(ui);
    // Fake Mute Detector's mark comes and goes, so the view is made again.
    let mut muted = app.client.state().voice.participants[0].clone();
    (muted.local, muted.muted) = (false, true);
    assert!(crate::call::stage::fake_muted(&muted));
    voice::turn([(&light, false)]);
    assert_eq!(voice::changed(), voice::Asks::View);
}

/// A speaking tile's glow fades out to nothing, never cut: above the top
/// row, where the stage's edge is, and over the tile beside it, which is
/// drawn after it, at the strongest glow.
#[test]
fn a_speaking_tiles_glow_fades_out_and_is_never_cut() {
    use iced_test::selector::Candidate;
    let _glow = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder, _) = in_call();
    super::green_rings(&mut app);
    // After the window, which sets it as Appearance keeps it.
    backcord_iced_kit::style::set_glow(100);
    // Two rows of three in a wide window, as tall as the stage lets them.
    super::change(&mut app, |state| {
        for index in 0..5 {
            let mut other = state.voice.participants[0].clone();
            other.id = format!("preview-glow-{index}");
            other.person = format!("glow-{index}");
            other.local = false;
            state.voice.participants.push(other);
        }
        for (index, person) in state.voice.participants.iter_mut().enumerate() {
            person.speaking = (index == 0).into();
            person.muted = false;
            person.connected = true;
            person.video = None;
        }
    });
    app.shell.frame = Size::new(1600.0, 640.0);
    crate::window_bar::fit_window(&mut app);
    let (_, _, rects, _) = crate::call::stage::stage(&app);
    assert!(
        (rects[0].y - backcord_iced_kit::style::GLOW_REACH).abs() <= 1.0,
        "the top row at the stage's edge: {rects:?}"
    );
    assert_eq!(rects[0].y, rects[1].y, "side by side: {rects:?}");
    let tile_id = iced::widget::Id::new(backcord_iced_kit::tile::TILE);
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut tiles = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } = candidate
                && *id == tile_id
            {
                tiles.push(bounds);
            }
            None::<()>
        });
        (tiles, super::drawn(&mut ui))
    };
    let (tiles, (width, _, loud)) = draw(&app);
    super::change(&mut app, |state| {
        state.voice.participants[0].speaking = false.into();
    });
    let (_, (_, _, quiet)) = draw(&app);
    let first = *tiles
        .iter()
        .min_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap())
        .expect("the tiles");
    let live = app.theme.live;
    // How much of the glow's green covers the pixel at (x, y), the
    // window's pixels being twice its units.
    let glow = |x: f32, y: f32| {
        let at = ((y as u32 * width + x as u32) * 4 + 1) as usize;
        let (lit, under) = (f32::from(loud[at]), f32::from(quiet[at]));
        let green = live.g * 255.0;
        if (green - under).abs() < 8.0 {
            return 0.0;
        }
        ((lit - under) / (green - under)).clamp(0.0, 1.0)
    };
    // From the tile's edge outwards, a pixel at a time, `steps` of them.
    let fades = |from: (f32, f32), step: (f32, f32), steps: u32, place: &str| {
        let seen: Vec<f32> = (0..steps)
            .map(|at| glow(from.0 + step.0 * at as f32, from.1 + step.1 * at as f32))
            .collect();
        assert!(seen[0] > 0.1, "it glows {place}: {seen:?}");
        assert!(*seen.last().unwrap() < 0.01, "to nothing {place}: {seen:?}");
        for pair in seen.windows(2) {
            assert!(
                pair[1] <= pair[0] + 0.01 && pair[0] - pair[1] < 0.04,
                "it fades out smoothly {place}, never cut: {seen:?}"
            );
        }
    };
    let reach = 2 * backcord_iced_kit::style::GLOW_REACH as u32 + 4;
    let middle = (first.x + first.width / 2.0) * 2.0;
    fades(
        (middle, first.y * 2.0 - 1.0),
        (0.0, -1.0),
        reach,
        "above the top row",
    );
    let across = (first.y + first.height / 2.0) * 2.0;
    fades(
        (first.x * 2.0 - 1.0, across),
        (-1.0, 0.0),
        reach,
        "by the stage's edge",
    );
    fades(
        ((first.x + first.width) * 2.0, across),
        (1.0, 0.0),
        reach,
        "over the tile beside it",
    );
    backcord_iced_kit::style::set_glow(backcord_iced_kit::style::DEFAULT_GLOW);
}

/// A speaking avatar's glow fades out to nothing, never cut by its row or
/// card: in the voice channel's list and on the account's card, at the
/// strongest glow.
#[test]
fn a_speaking_avatars_glow_fades_out_in_the_list_and_on_the_card() {
    let _glow = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    // After the window, which sets it as Appearance keeps it.
    backcord_iced_kit::style::set_glow(100);
    let you = app.client.state().voice.participants[0].clone();
    // Their row is there at once: gliding in, it wouldn't be drawn yet.
    crate::widgets::motion::set_reduce_motion(true);
    super::change(&mut app, |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        }];
    });
    crate::widgets::motion::set_reduce_motion(false);
    let speak = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            for person in &mut state.voice.participants {
                person.speaking = speaking.into();
                person.muted = false;
                person.connected = true;
                person.video = None;
            }
        });
    };
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui)
    };
    speak(&mut app, true);
    let (width, height, loud) = draw(&app);
    speak(&mut app, false);
    let (_, _, quiet) = draw(&app);
    let live = app.theme.live;
    // How much of the glow's green covers the pixel at (x, y).
    let glow = |x: u32, y: u32| {
        let at = ((y * width + x) * 4 + 1) as usize;
        let (lit, under) = (f32::from(loud[at]), f32::from(quiet[at]));
        let green = live.g * 255.0;
        if (green - under).abs() < 8.0 {
            return 0.0;
        }
        ((lit - under) / (green - under)).clamp(0.0, 1.0)
    };
    // In the sidebar, the list above the card and the card: from past
    // where the glow reaches down to the ring's middle, then from its left
    // to its middle, it fades in smoothly from nothing to the ring.
    let sidebar = width / 4;
    let card = height * 85 / 100;
    for (rows, place) in [
        (0..card, "in the voice channel's list"),
        (card..height, "on the card"),
    ] {
        let changed: Vec<(u32, u32)> = rows
            .flat_map(|y| (0..sidebar).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                // Green, not the name's ink, which speaking lights too.
                let at = ((y * width + x) * 4) as usize;
                loud[at..at + 4] != quiet[at..at + 4] && loud[at + 1] > loud[at].saturating_add(16)
            })
            .collect();
        assert!(!changed.is_empty(), "it glows {place}");
        let top = changed.iter().map(|&(_, y)| y).min().unwrap();
        let bottom = changed.iter().map(|&(_, y)| y).max().unwrap();
        let left = changed.iter().map(|&(x, _)| x).min().unwrap();
        let right = changed.iter().map(|&(x, _)| x).max().unwrap();
        let (middle, across) = ((left + right) / 2, (top + bottom) / 2);
        // Out past where the glow can reach, in the window's pixels.
        let out = 2 * backcord_iced_kit::style::GLOW_REACH as u32;
        for (seen, side) in [
            (
                (top.saturating_sub(out)..across)
                    .map(|y| glow(middle, y))
                    .collect::<Vec<f32>>(),
                "above",
            ),
            (
                (left.saturating_sub(out)..middle)
                    .map(|x| glow(x, across))
                    .collect(),
                "beside",
            ),
        ] {
            let ring = seen.iter().position(|&lit| lit > 0.5).unwrap_or(seen.len());
            assert!(seen[0] < 0.03, "from nothing {side} it {place}: {seen:?}");
            assert!(ring > 4, "a glow {side} it {place}: {seen:?}");
            for pair in seen[..ring].windows(2) {
                assert!(
                    pair[1] + 0.01 >= pair[0] && pair[1] - pair[0] < 0.08,
                    "it fades smoothly {side} it {place}, never cut: {seen:?}"
                );
            }
        }
    }
    backcord_iced_kit::style::set_glow(backcord_iced_kit::style::DEFAULT_GLOW);
}

/// Speaking lights in profile colours, off unless turned on: off, the
/// ring and glow of those speaking are green, in the voice channel's list
/// and on the call's tiles; on, they run from their profile theme's top
/// colour down to its foot one, lit as neon, else take their profile's one
/// colour; quiet, nothing shows either way.
#[test]
fn speaking_lights_take_their_profile_colours() {
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    assert_eq!(app.layout.prefs.avatar_glow, None, "off unless turned on");
    // This account, listed under its voice channel as Discord lists it.
    let you = app.client.state().voice.participants[0].clone();
    super::change(&mut app, |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        }];
    });
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui)
    };
    let speak = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            for person in &mut state.voice.participants {
                person.speaking = speaking.into();
                person.muted = false;
                person.connected = true;
                person.video = None;
            }
        });
    };
    let keys: Vec<String> = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .flat_map(|person| [person.id.clone(), person.person.clone()])
        .collect();
    // The pixels speaking changes, where across the window (in hundredths)
    // and how far down, and their colour.
    let lights = |app: &mut App, on: bool| {
        app.layout.prefs.avatar_glow = on.then_some(true);
        speak(app, false);
        let (width, height, quiet) = draw(app);
        speak(app, true);
        let (_, _, loud) = draw(app);
        speak(app, false);
        quiet
            .chunks(4)
            .zip(loud.chunks(4))
            .enumerate()
            .filter(|(_, (quiet, loud))| quiet != loud)
            .map(|(at, (_, loud))| {
                let at = at as u32;
                (
                    at % width * 100 / width,
                    at / width,
                    [loud[0], loud[1], loud[2]],
                )
            })
            .map(|(across, down, colour)| (across, down * 100 / height, colour))
            .collect::<Vec<_>>()
    };
    // Those above the account's card at the window's foot, and those of
    // the card, whose own ring takes the same colours.
    let above = |pixels: &[(u32, u32, [u8; 3])]| -> Vec<(u32, u32, [u8; 3])> {
        pixels
            .iter()
            .copied()
            .filter(|(_, down, _)| *down < 85)
            .collect()
    };
    let card = |pixels: &[(u32, u32, [u8; 3])]| -> Vec<(u32, u32, [u8; 3])> {
        pixels
            .iter()
            .copied()
            .filter(|(_, down, _)| *down >= 85)
            .collect()
    };
    // Those mostly of `channel` on one `side`, and how far down they are
    // on average.
    let tinted = |pixels: &[(u32, u32, [u8; 3])], channel: usize, side: &std::ops::Range<u32>| {
        let found: Vec<u32> = pixels
            .iter()
            .filter(|(across, _, colour)| {
                side.contains(across)
                    && (0..3)
                        .filter(|&other| other != channel)
                        .all(|other| colour[channel] > colour[other].saturating_add(40))
            })
            .map(|(_, down, _)| *down)
            .collect();
        let count = found.len() as u32;
        (count, found.iter().sum::<u32>() / count.max(1))
    };
    // The sidebar is the window's left quarter, the stage right of it.
    let places = [(0..25, "the voice channel's list"), (30..100, "the stage")];
    super::change(&mut app, |state| {
        for key in &keys {
            state
                .profile_themes
                .insert(key.clone(), [0x0066_0000, 0x0000_0066]);
        }
    });
    let green_all = lights(&mut app, false);
    let themed_all = lights(&mut app, true);
    // The card's ring: green off, the theme's red and blue on.
    let left = 0..25;
    let (lit, _) = tinted(&card(&green_all), 1, &left);
    assert!(lit > 0, "off, the card's ring is green");
    let (red, _) = tinted(&card(&themed_all), 0, &left);
    let (blue, _) = tinted(&card(&themed_all), 2, &left);
    let (lit, _) = tinted(&card(&themed_all), 1, &left);
    assert!(
        red > 0 && blue > 0 && lit == 0,
        "on, the card's ring in the theme's red and blue: {red} {blue} {lit}"
    );
    let green = above(&green_all);
    let themed = above(&themed_all);
    for (side, place) in &places {
        let (lit, _) = tinted(&green, 1, side);
        let (red, _) = tinted(&green, 0, side);
        assert!(lit > 0 && red == 0, "off, green in {place}: {lit} {red}");
        let (red, red_down) = tinted(&themed, 0, side);
        let (blue, blue_down) = tinted(&themed, 2, side);
        let (lit, _) = tinted(&themed, 1, side);
        assert!(
            red > 0 && blue > 0 && lit == 0,
            "on, the theme's red and blue in {place}, no green: {red} {blue} {lit}"
        );
        assert!(
            red_down < blue_down,
            "its top colour above, its foot below, in {place}: {red_down} {blue_down}"
        );
    }
    // The ring glows as the green one does, on the stage, where the tile's
    // larger than its ring.
    let stage = |pixels: &[(u32, u32, [u8; 3])]| {
        pixels
            .iter()
            .filter(|(across, _, _)| places[1].0.contains(across))
            .count()
    };
    assert!(
        stage(&themed) * 10 >= stage(&green) * 9,
        "it glows: {} pixels against {}",
        stage(&themed),
        stage(&green)
    );
    // Quiet, nothing: the same as off.
    speak(&mut app, false);
    app.layout.prefs.avatar_glow = None;
    let (_, _, off) = draw(&app);
    app.layout.prefs.avatar_glow = Some(true);
    let (_, _, on) = draw(&app);
    assert!(off == on, "nothing while they're quiet");
    // Their profile's one colour, a dark blue, lit.
    super::change(&mut app, |state| {
        state.profile_themes.clear();
        for key in &keys {
            state.profile_accents.insert(key.clone(), 0x0000_0033);
        }
    });
    let plain = above(&lights(&mut app, true));
    for (side, place) in &places {
        let (blue, _) = tinted(&plain, 2, side);
        let (others, _) = tinted(&plain, 0, side);
        let (lit, _) = tinted(&plain, 1, side);
        assert!(
            blue > 0 && others == 0 && lit == 0,
            "their dark blue, lit, in {place}: {blue} {others} {lit}"
        );
    }
}

/// A headset plugged in after the start is offered on the account's card,
/// as Phoenix's: Switch Input + Output chooses its microphone and
/// speakers; Don't suggest again keeps it from being offered again.
#[test]
fn a_headset_plugged_in_is_offered_and_switched_to() {
    use crate::call::new_device::Event as Suggestion;
    use backcord_core::{Endpoint, Endpoints};
    let (mut app, _folder) = preview();
    let device = |id: &str, name: &str| Endpoint {
        id: id.into(),
        name: name.into(),
        card: Some(if id.starts_with("arctis") { "5" } else { "1" }.into()),
        hardware: None,
    };
    let listed = |app: &mut App, microphones: Vec<Endpoint>, speakers: Vec<Endpoint>| {
        let _ = app.update(crate::app::Message::Call(Event::NewDevice(
            Suggestion::Listed(Endpoints {
                microphones,
                speakers,
            }),
        )));
    };
    let start = (
        vec![device("desk", "Desk Mic")],
        vec![device("speakers", "Speakers")],
    );
    listed(&mut app, start.0.clone(), start.1.clone());
    assert!(
        !shows(&app, "Switch Input + Output"),
        "nothing new at the start"
    );
    let plugged = (
        vec![
            device("desk", "Desk Mic"),
            device("arctis-mic", "Arctis 7 Mono"),
        ],
        vec![
            device("speakers", "Speakers"),
            device("arctis-out", "Arctis 7 Analog Stereo"),
        ],
    );
    listed(&mut app, plugged.0.clone(), plugged.1.clone());
    assert!(shows(&app, "Switch Input"));
    assert!(shows(&app, "Switch Output"));
    assert!(shows(&app, "Don't suggest Arctis 7 again"));
    interact(&mut app, |ui| {
        ui.click("Switch Input + Output").expect("the switch");
    });
    let voice = &app.client.state().voice;
    assert_eq!(voice.microphone.as_deref(), Some("arctis-mic"));
    assert_eq!(voice.speaker.as_deref(), Some("arctis-out"));
    assert!(!shows(&app, "Switch Input + Output"), "answered, it goes");
    // Unplugged and plugged again, while another is chosen, it's offered
    // again, until it's not to be suggested.
    app.client
        .dispatch(Action::Voice(voice::Command::Microphone("desk".into())));
    app.client
        .dispatch(Action::Voice(voice::Command::Speaker("speakers".into())));
    listed(&mut app, start.0.clone(), start.1.clone());
    listed(&mut app, plugged.0.clone(), plugged.1.clone());
    assert!(shows(&app, "Switch Input + Output"));
    interact(&mut app, |ui| {
        ui.click("Don't suggest Arctis 7 again").expect("the link");
    });
    assert!(app.layout.ignored_devices.contains("arctis-mic"));
    listed(&mut app, start.0, start.1);
    listed(&mut app, plugged.0, plugged.1);
    assert!(!shows(&app, "Switch Input + Output"), "not suggested again");
}

/// With Flaming buttons, Backy, BACKCORD's mascot, burns before noise
/// suppression's toggle in the dock, red as he's drawn (not blue), moving
/// only while the flames do; he takes no click, and the toggle beside
/// him still turns noise suppression off. Without, he's gone.
#[test]
fn backy_burns_beside_noise_suppression_and_takes_no_click() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The theme's own orange would pass for fire.
    super::green_rings(&mut app);
    // The call in a Discord server's voice channel, where the toggle shows.
    app.client.app.state.voice.room = Some(backcord_core::discord::room_id("10", "20"));
    app.layout.prefs.flaming_buttons = Some(true);
    app.shell.focused = true;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    // The dock's top row, as the card's own test finds it: the phone 12 px
    // in from the card's end, the toggle a button and a gap before it,
    // Backy 8 px before that, as tall as the row.
    let (wide, high, rgba) = super::drawn(&mut card(&app));
    let scale = wide as f32 / WIDTH;
    let pixel = |rgba: &[u8], x: f32, y: f32| {
        let at = (((y * scale) as usize) * wide as usize + (x * scale) as usize) * 4;
        rgba[at..at + 3].to_vec()
    };
    let top = (0..high as usize)
        .map(|y| y as f32 / scale)
        .find(|&y| pixel(&rgba, 150.0, y) != pixel(&rgba, 150.0, 0.0))
        .expect("the card");
    let dock = top + 1.0 + 12.0 + crate::call::backy::HIGH / 2.0;
    let toggle = WIDTH - 8.0 - 12.0 - 16.0 - 32.0 - 4.0;
    let backy = toggle - 16.0 - 8.0 - crate::call::backy::WIDE / 2.0;
    let (half_wide, half_high) = (
        crate::call::backy::WIDE / 2.0,
        crate::call::backy::HIGH / 2.0,
    );
    let area = |rgba: &[u8]| -> Vec<u8> {
        let rows = ((dock - half_high) * scale) as usize..((dock + half_high) * scale) as usize;
        let columns =
            ((backy - half_wide) * scale) as usize..((backy + half_wide) * scale) as usize;
        rows.flat_map(|y| columns.clone().map(move |x| (y * wide as usize + x) * 4))
            .flat_map(|at| rgba[at..at + 4].to_vec())
            .collect()
    };
    // Bright fire: red, orange or yellow, little blue.
    let fire = |rgba: &[u8]| {
        area(rgba)
            .chunks_exact(4)
            .filter(|pixel| pixel[0] > 180 && pixel[2] < 90 && pixel[0] >= pixel[1])
            .count()
    };
    let burning = fire(&rgba);
    assert!(burning > 100, "Backy burns, red: {burning}");
    // His loop shows the same frame again after half a second, so on a busy
    // PC one look could find him where he was: a few looks, unevenly spaced.
    let moves = |app: &App, from: &[u8]| {
        (0..8).any(|look| {
            std::thread::sleep(std::time::Duration::from_millis(130 + 17 * look));
            area(&super::drawn(&mut card(app)).2) != from
        })
    };
    assert!(moves(&app, &area(&rgba)), "and moves");
    // Out of focus it burns on, unless Animate is Only focused.
    app.shell.focused = false;
    let first = area(&super::drawn(&mut card(&app)).2);
    assert!(moves(&app, &first), "out of focus too");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    let still = area(&super::drawn(&mut card(&app)).2);
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert_eq!(
        area(&super::drawn(&mut card(&app)).2),
        still,
        "held out of focus"
    );
    app.shell.focused = true;
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    assert!(
        click(&app, Point::new(backy, dock)).is_empty(),
        "he takes no click"
    );
    let on = app.layout.voice.noise_suppression;
    for message in click(&app, Point::new(toggle, dock)) {
        let _ = app.update(message);
    }
    assert_ne!(
        app.layout.voice.noise_suppression, on,
        "the toggle still works"
    );
    app.layout.prefs.flaming_buttons = Some(false);
    assert_eq!(
        fire(&super::drawn(&mut card(&app)).2),
        0,
        "switched off, gone"
    );
}

/// Themes' Neon icons and text (on as BACKCORD starts, off in the other
/// tests): the account card's icons and the call's status glow softly
/// round them, brighter there and nowhere darker, with flames on and off;
/// the card's layout doesn't move, so its buttons still press.
#[test]
fn neon_icons_glow_round_the_cards_icons_and_leave_its_layout_be() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    app.layout.prefs.neon_icons = Some(true);
    // As strong as in a theme that brings no strength of its own.
    app.layout.prefs.neon_icons_glow = Some(crate::pictures::NEON_ICONS);
    assert_eq!(
        crate::pictures::neon(&app.layout.prefs),
        crate::pictures::NEON_ICONS
    );
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let light = |pixel: &[u8]| u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]);
    for flames in [Some(false), None] {
        app.layout.prefs.flaming_buttons = flames;
        app.shell.focused = false;
        app.layout.prefs.neon_icons = Some(false);
        let plain = super::drawn(&mut card(&app)).2;
        app.layout.prefs.neon_icons = Some(true);
        let lit = super::drawn(&mut card(&app)).2;
        let (mut brighter, mut darker) = (0, 0);
        for (lit, plain) in lit.chunks_exact(4).zip(plain.chunks_exact(4)) {
            let (lit, plain) = (light(lit), light(plain));
            if lit > plain + 12 {
                brighter += 1;
            } else if plain > lit + 12 {
                darker += 1;
            }
        }
        assert!(brighter > 300, "it glows ({flames:?}): {brighter}");
        assert!(
            darker * 20 < brighter,
            "and darkens little ({flames:?}): {darker}"
        );
    }
    // In one colour chosen, red, the glow is red, not the icons' own.
    app.layout.prefs.flaming_buttons = Some(false);
    app.layout.prefs.neon_icons = Some(false);
    let plain = super::drawn(&mut card(&app)).2;
    app.layout.prefs.neon_icons = Some(true);
    app.layout.prefs.neon_icons_mono = Some(true);
    app.layout.prefs.neon_icons_colour = Some(0xFF0000);
    let red = super::drawn(&mut card(&app)).2;
    let (mut reds, mut others) = (0, 0);
    for (lit, plain) in red.chunks_exact(4).zip(plain.chunks_exact(4)) {
        let delta = [0, 1, 2].map(|i| i32::from(lit[i]) - i32::from(plain[i]));
        if delta.iter().any(|delta| *delta > 12) {
            if delta[0] > delta[1] + 8 && delta[0] > delta[2] + 8 {
                reds += 1;
            } else {
                others += 1;
            }
        }
    }
    assert!(reds > 200, "a red glow: {reds}");
    assert!(others * 4 < reds, "little else: {others} of {reds}");
    app.layout.prefs.neon_icons_mono = None;
    app.layout.prefs.neon_icons_colour = None;
    // The microphone still mutes, where it was.
    let row = ROOM - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    let muted = app.client.state().voice.muted;
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    for message in click(&app, Point::new(148.0, row)) {
        let _ = app.update(message);
    }
    let _ = app.sync();
    assert_eq!(app.client.state().voice.muted, !muted);
}

/// Neon icons and text in the channel list and the call's view: only the
/// voice channel this account is in has its speaker glow, never another
/// channel's, nor any once it has left; the call view's header buttons
/// glow, a text channel's don't; muted, this account's mark glows on its
/// tile.
#[test]
fn neon_lights_only_the_voice_channel_this_account_is_in_and_the_call_views_header() {
    let (mut app, _folder, room) = in_call();
    app.layout.prefs.neon_icons_glow = Some(crate::pictures::NEON_ICONS);
    app.shell.focused = false;
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some(room.as_str()),
        "the call's view"
    );
    let text_room = app
        .client
        .state()
        .scoped_rooms()
        .find(|listed| !listed.voice && !listed.direct && listed.parent.is_none())
        .map(|listed| listed.id.clone())
        .expect("a text channel");
    // The window, its scale, and the bounds of the text `label`.
    let drawn = |app: &App, label: &str| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let found = ui
            .find(label)
            .map(|found| found.bounds())
            .unwrap_or_else(|_| panic!("{label:?}"));
        let (wide, _, rgba) = super::drawn(&mut ui);
        (
            rgba,
            wide as f32 / app.shell.frame.width,
            wide as usize,
            found,
        )
    };
    let changed = |app: &mut App, label: &str| {
        app.layout.prefs.neon_icons = Some(false);
        let (plain, scale, wide, found) = drawn(app, label);
        app.layout.prefs.neon_icons = Some(true);
        let (lit, _, _, _) = drawn(app, label);
        // The rows that changed, in the window's units, with the x they
        // changed at.
        let changes = plain
            .chunks_exact(4)
            .zip(lit.chunks_exact(4))
            .enumerate()
            .filter(|(_, (plain, lit))| plain != lit)
            .map(|(at, _)| ((at % wide) as f32 / scale, (at / wide) as f32 / scale))
            .collect::<Vec<_>>();
        (changes, found)
    };
    // The channel list, above the account's card.
    let list = |&(x, y): &(f32, f32)| (72.0..376.0).contains(&x) && y < 500.0;
    let (changes, lounge) = changed(&mut app, "Lounge");
    let in_list = changes.iter().filter(|at| list(at)).collect::<Vec<_>>();
    assert!(
        in_list.len() > 20,
        "the lounge's speaker glows: {}",
        in_list.len()
    );
    assert!(
        in_list
            .iter()
            .all(|(_, y)| (lounge.y - 12.0..lounge.y + lounge.height + 12.0).contains(y)),
        "and nothing else in the list"
    );
    // The call's view: its header's buttons glow.
    assert!(
        changes
            .iter()
            .filter(|&&(x, y)| x > 376.0 && y < 48.0)
            .count()
            > 20,
        "the call view's header glows"
    );
    // Muted, the mark on its tile glows.
    let _ = crate::call::update(&mut app, Event::Mute);
    let _ = app.sync();
    assert!(app.client.state().voice.muted);
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(
        changes
            .iter()
            .any(|&(x, y)| x > 376.0 && (100.0..600.0).contains(&y)),
        "the muted mark on the tile glows"
    );
    let _ = crate::call::update(&mut app, Event::Mute);
    let _ = app.sync();
    // A text channel's header has none; the lounge's speaker still glows.
    app.client.dispatch(Action::SelectRoom(text_room));
    let _ = app.sync();
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(changes.iter().any(list), "the lounge's speaker");
    assert!(
        changes.iter().all(|&(x, y)| !(x > 376.0 && y < 48.0)),
        "no glow in a text channel's header"
    );
    // Out of the call, no channel glows.
    app.client
        .dispatch(Action::Voice(backcord_core::voice::Command::Leave));
    let _ = app.sync();
    assert!(!app.client.state().voice.active(), "left");
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(!changes.iter().any(list), "no channel glows out of a call");
}

/// Themes' Avatar neon: a soft halo round the round avatar on a call's
/// tile, in the avatar's own colours by default, each side as that side
/// of the picture (blue left, red right); in one colour, the theme's
/// accent, alike all round; switched off, none.
#[test]
fn avatar_neon_glows_round_a_tiles_avatar_in_its_own_colours_or_one() {
    let (mut app, _folder, _) = in_call();
    app.shell.focused = false;
    // This account's avatar: a ring blue on its left half and red on its
    // right, grey inside it and in its corners, so the tile's ground (the
    // avatar's commonest colour) is grey.
    let url = "https://cdn.example/avatars/two-sided.png".to_owned();
    let side = 128u32;
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    for (at, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((at as u32 % side) as f32, (at as u32 / side) as f32);
        let half = side as f32 / 2.0;
        let out = ((x + 0.5 - half).powi(2) + (y + 0.5 - half).powi(2)).sqrt() / half;
        let colour = if !(0.55..1.0).contains(&out) {
            [90, 90, 90, 255]
        } else if x < half {
            [20, 60, 230, 255]
        } else {
            [220, 30, 40, 255]
        };
        pixel.copy_from_slice(&colour);
    }
    app.client.app.state.pictures.insert(
        url.clone(),
        std::sync::Arc::new(backcord_core::chat::Picture {
            width: side,
            height: side,
            rgba: backcord_core::chat::Pixels::new(side, side, rgba),
            animation: None,
        }),
    );
    let voice = &mut app.client.app.state.voice;
    assert!(!voice.participants.is_empty());
    for person in &mut voice.participants {
        person.avatar = Some(url.clone());
    }
    let drawn = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (wide, _, rgba) = super::drawn(&mut ui);
        (rgba, wide as usize)
    };
    app.layout.prefs.avatar_neon = Some(false);
    // Drawn once first: what the first frame makes (the avatar's copies at
    // its sizes) is in place for every one compared.
    let _ = drawn(&app);
    let (plain, wide) = drawn(&app);
    // How much the halo added to each channel, on the mean, left and
    // right of its middle, as `[r, g, b]`, and how many pixels it changed.
    let sides = |lit: &[u8]| {
        let changed: Vec<(usize, [f32; 3])> = plain
            .chunks_exact(4)
            .zip(lit.chunks_exact(4))
            .enumerate()
            .filter(|(_, (plain, lit))| plain != lit)
            .map(|(at, (plain, lit))| {
                (
                    at % wide,
                    [0, 1, 2].map(|i| f32::from(lit[i]) - f32::from(plain[i])),
                )
            })
            .collect();
        if changed.is_empty() {
            return (0, [0.0; 3], [0.0; 3]);
        }
        let middle = changed.iter().map(|(x, _)| *x).sum::<usize>() / changed.len();
        let mean = |left: bool| {
            let picked: Vec<[f32; 3]> = changed
                .iter()
                .filter(|(x, _)| (*x < middle) == left)
                .map(|(_, colour)| *colour)
                .collect();
            let count = picked.len().max(1) as f32;
            picked.iter().fold([0.0; 3], |sum, colour| {
                [0, 1, 2].map(|i| sum[i] + colour[i] / count)
            })
        };
        (changed.len(), mean(true), mean(false))
    };
    app.layout.prefs.avatar_neon = Some(true);
    let lit = drawn(&app).0;
    // Where the halo glows, which turned off must leave as it was; the
    // tile's name pill elsewhere may change as the call goes on.
    let halo: Vec<bool> = lit
        .chunks_exact(4)
        .zip(plain.chunks_exact(4))
        .map(|(lit, plain)| lit != plain)
        .collect();
    let (count, left, right) = sides(&lit);
    assert!(count > 200, "it glows: {count}");
    assert!(left[2] > left[0] + 10.0, "blue on the left: {left:?}");
    assert!(right[0] > right[2] + 10.0, "red on the right: {right:?}");
    app.layout.prefs.avatar_neon_mono = Some(true);
    let (count, left, right) = sides(&drawn(&app).0);
    assert!(count > 200, "it glows: {count}");
    for i in 0..3 {
        assert!(
            (left[i] - right[i]).abs() < 12.0,
            "one colour: {left:?} {right:?}"
        );
    }
    // In the colour chosen rather than the accent: green.
    app.layout.prefs.avatar_neon_colour = Some(0x39FF6A);
    let (count, left, right) = sides(&drawn(&app).0);
    assert!(count > 200, "it glows: {count}");
    for side in [left, right] {
        assert!(
            side[1] > side[0] + 10.0 && side[1] > side[2] + 10.0,
            "green: {side:?}"
        );
    }
    app.layout.prefs.avatar_neon = Some(false);
    let off = drawn(&app).0;
    let left_lit = off
        .chunks_exact(4)
        .zip(plain.chunks_exact(4))
        .zip(&halo)
        .filter(|((off, plain), halo)| **halo && off != plain)
        .count();
    assert_eq!(left_lit, 0, "off, none");
}

/// Turning the camera on asks "Ready to video chat?" first, its preview
/// over the window: Cancel leaves it off, Turn On Camera turns it on, and
/// with Always preview video off (kept in `layout.json`) it goes on at
/// once.
#[test]
fn the_camera_asks_with_its_preview_before_going_on() {
    use crate::call::camera_preview::Event as Preview;
    let (mut app, folder, _room) = in_call();
    let off = backcord_core::voice::CameraPhase::Off;
    let _ = crate::call::update(&mut app, Event::Camera);
    assert!(app.call.camera_preview.is_some());
    assert!(shows(&app, "Ready to video chat?"));
    assert!(shows(&app, "Turn On Camera"));
    assert!(shows(&app, "Always preview video"));
    assert_eq!(app.client.state().voice.camera_phase, off);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Cancel));
    assert!(app.call.camera_preview.is_none());
    assert!(!shows(&app, "Ready to video chat?"));
    assert_eq!(
        app.client.state().voice.camera_phase,
        off,
        "Cancel leaves it off"
    );
    let _ = crate::call::update(&mut app, Event::Camera);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Confirm));
    assert!(app.call.camera_preview.is_none());
    assert_ne!(app.client.state().voice.camera_phase, off);
    let _ = crate::call::update(&mut app, Event::Camera);
    assert_eq!(app.client.state().voice.camera_phase, off);
    // Always preview video off: on at once, and so after a restart.
    let _ = crate::call::update(&mut app, Event::Camera);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Always(false)));
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Cancel));
    let _ = crate::call::update(&mut app, Event::Camera);
    assert!(app.call.camera_preview.is_none());
    assert_ne!(app.client.state().voice.camera_phase, off);
    let again = super::start(&folder, true);
    assert_eq!(again.layout.voice.camera_preview, Some(false));
}

/// The call grid's choices in the voice menus of its tiles: one's own
/// Show My Own Camera, Show Non-Video Participants and Hide Names, each
/// kept in `layout.json`.
#[test]
fn the_call_grid_hides_your_camera_those_without_one_and_the_names() {
    use crate::app::Message;
    use crate::call::stage::Slot;
    let (mut app, folder, room) = in_call();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    let people = |app: &App| {
        crate::call::stage::stage(app)
            .0
            .into_iter()
            .filter(|slot| matches!(slot, Slot::Person(_)))
            .count()
    };
    let me = app.client.state().voice.participants[0].person.clone();
    let choose = |app: &mut App, user: &str, label: &str| {
        let _ = crate::call::update(
            app,
            Event::Person(room.clone(), user.to_owned(), Point::new(400.0, 300.0)),
        );
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.as_ref().expect("a voice menu");
        let at = menu.rows.iter().position(|row| row.label == label);
        if let Some(at) = at {
            let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
        }
        app.win.menu = None;
        at.is_some()
    };
    let total = people(&app);
    assert!(
        !choose(&mut app, "bob", "Show My Own Camera"),
        "only in one's own menu"
    );
    assert!(choose(&mut app, &me, "Show Non-Video Participants"));
    assert_eq!(app.layout.voice.show_non_video, Some(false));
    assert_eq!(people(&app), total - 1, "this account films nothing");
    // Filming, its own tile is back, unless Show My Own Camera is off.
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    assert_eq!(people(&app), total);
    assert!(choose(&mut app, &me, "Show My Own Camera"));
    assert_eq!(app.layout.voice.show_self_video, Some(false));
    assert_eq!(people(&app), total - 1);
    assert!(shows(&app, "Bob"));
    assert!(choose(&mut app, "bob", "Hide Names"));
    assert!(app.layout.voice.hide_tile_names);
    let again = super::start(&folder, true);
    assert_eq!(again.layout.voice.show_non_video, Some(false));
    assert_eq!(again.layout.voice.show_self_video, Some(false));
    assert!(again.layout.voice.hide_tile_names);
}

/// The clocks the window shows, such as `0:42` or `1:02:03`.
fn clocks(app: &App) -> usize {
    use iced_test::{Simulator, selector::Candidate};
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let mut count = 0;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = &candidate {
            let parts: Vec<&str> = content.split(':').collect();
            let digits = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            if (2..=3).contains(&parts.len())
                && parts.iter().all(digits)
                && parts[1..].iter().all(|part| part.len() == 2)
            {
                count += 1;
            }
        }
        None::<()>
    });
    count
}

/// Call Timer, on unless turned off: the call's clock beside the dock's
/// status, and each person in a voice channel timed from when they were
/// first seen there; someone gone is forgotten. Off, neither shows and
/// nobody is timed.
#[test]
fn call_timer_times_the_call_and_each_person_in_voice() {
    use std::sync::Arc;
    let (mut app, _folder, room) = in_call();
    let sam = backcord_core::chat::VoicePerson {
        id: "sam".into(),
        name: "Sam".into(),
        ..Default::default()
    };
    let riley = backcord_core::chat::VoicePerson {
        id: "riley".into(),
        name: "Riley".into(),
        ..Default::default()
    };
    let people = |app: &mut App, people: Vec<backcord_core::chat::VoicePerson>| {
        let room = room.clone();
        change(app, move |state| {
            let lounge = state.rooms.iter_mut().find(|found| found.id == room);
            Arc::make_mut(lounge.expect("the Lounge")).people = people;
        });
    };
    people(&mut app, vec![sam.clone()]);
    assert!(app.call.since.is_some(), "the call is timed");
    let since = app.call.seen.since(&room, "sam").expect("Sam is timed");
    assert_eq!(clocks(&app), 2, "the dock's clock and Sam's");
    // Riley comes: Sam keeps his time, and she starts hers.
    people(&mut app, vec![sam.clone(), riley.clone()]);
    assert_eq!(app.call.seen.since(&room, "sam"), Some(since));
    assert!(app.call.seen.since(&room, "riley").is_some());
    assert_eq!(clocks(&app), 3);
    // Sam leaves and comes back: timed again from then.
    people(&mut app, vec![riley.clone()]);
    assert_eq!(app.call.seen.since(&room, "sam"), None, "forgotten");
    people(&mut app, vec![riley, sam]);
    assert!(
        app.call
            .seen
            .since(&room, "sam")
            .is_some_and(|again| again > since)
    );
    // Off: no clocks, and nobody kept.
    app.layout.prefs.call_timer = Some(false);
    let _ = app.sync();
    assert_eq!(clocks(&app), 0);
    assert_eq!(app.call.seen.since(&room, "riley"), None);
}

/// VC Panel Settings, off unless turned on: the dock shows the input and
/// output volumes, which set them as the device menus do, and the devices
/// in use, which open their menus.
#[test]
fn vc_panel_settings_puts_the_volumes_and_devices_in_the_dock() {
    let (mut app, _folder, _room) = in_call();
    assert!(!shows(&app, "Input Volume"), "off unless turned on");
    app.layout.prefs.vc_panel_settings = Some(true);
    assert!(shows(&app, "Input Volume"));
    assert!(shows(&app, "Output Volume"));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 150, true));
    assert_eq!(app.layout.voice.speaker_volume, Some(150));
    let voice = &app.client.state().voice;
    let (rows, current) =
        crate::call::popups::device_rows(&voice.microphones, voice.microphone.as_deref());
    let name = current
        .and_then(|current| rows.into_iter().nth(current))
        .unwrap_or_else(|| "System default".to_owned());
    interact(&mut app, |ui| {
        ui.click(name.as_str()).expect("the microphone in use");
    });
    assert_eq!(app.call.popup, Some(Popup::Input), "the microphone's menu");
}

#[test]
fn a_shared_screens_sound_can_come_from_one_app_alone_and_is_kept() {
    use crate::app::Message;
    let (mut app, folder) = preview();
    // The list opens, with the chosen app even while it plays nothing.
    let _ = app.update(Message::Call(Event::StreamApp(Some("Spotify".into()))));
    assert_eq!(app.layout.voice.stream_app.as_deref(), Some("Spotify"));
    assert_eq!(
        backcord_core::volume::stream_app().as_deref(),
        Some("Spotify")
    );
    let _ = app.update(Message::Call(Event::StreamApps));
    assert_eq!(
        app.call.stream_apps.as_deref(),
        Some(&["Spotify".to_owned()][..])
    );
    let _ = app.update(Message::Call(Event::StreamApps));
    assert!(app.call.stream_apps.is_none());
    crate::layout::flush(folder.path());
    let saved = crate::layout::Layout::read(folder.path());
    assert_eq!(saved.voice.stream_app.as_deref(), Some("Spotify"));
    // Every app again.
    let _ = app.update(Message::Call(Event::StreamApp(None)));
    assert_eq!(backcord_core::volume::stream_app(), None);
}

/// Devices' "A video file…": the file chosen is listed with the devices,
/// picked, and is what Go Live shares.
#[test]
fn a_video_file_chosen_is_listed_and_picked_to_share() {
    use crate::call::ShareEvent;
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::Tab(
            crate::call::popups::share::ShareTab::Devices,
        )),
    );
    assert!(shows(&app, "A video file…"));
    let path = std::path::PathBuf::from("/videos/trailer.mp4");
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::FileChosen(count - 1, Some(path.clone()))),
    );
    let share = app.call.share.as_ref().expect("the menu");
    assert!(
        !share.sources.contains(&Source::File(path.clone())),
        "chosen in a menu closed since"
    );
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::FileChosen(count, Some(path.clone()))),
    );
    let share = app.call.share.as_ref().expect("the menu");
    assert_eq!(share.sources[share.pick], Source::File(path));
    assert!(shows(&app, "trailer.mp4"));
}

/// The call in Lounge as the voice thread says it is, heard by the core too.
fn lounge_heard(app: &mut App, (muted, deafened, unmutes): (bool, bool, bool)) {
    app.client
        .apply(backcord_core::chat::Event::Voice(voice::State {
            phase: voice::Phase::Connected,
            room: Some("discord:10:14".into()),
            muted,
            deafened,
            unmute_on_undeafen: unmutes,
            ..voice::State::default()
        }));
    let _ = app.sync();
}

/// However a call ends after a sleep, even before the window heard that the
/// call muted itself, Anti-Disconnect joins it again muted; deafened, it
/// stays so. Without a sleep it's joined as it was.
#[test]
fn anti_disconnect_joins_a_call_slept_through_again_muted() {
    for error in [
        "You were disconnected from the voice channel.",
        "Discord voice disconnected. Join again to reconnect.",
        "Lost the connection to Discord. Join again when it's back.",
    ] {
        for (says, slept, told) in [
            ((false, false, false), true, vec![]),
            ((false, false, false), false, vec!["unmute"]),
            ((true, true, true), true, vec!["deafen"]),
            ((true, true, true), false, vec!["deafen unmuted"]),
        ] {
            let (mut app, _folder) = lounge_to_join();
            app.client.dispatch(Action::AntiDisconnect(true));
            lounge_heard(&mut app, (true, false, false));
            lounge_heard(&mut app, (false, false, false));
            lounge_heard(&mut app, says);
            app.client.sent.clear();
            if slept {
                crate::call::pretend_slept();
            }
            app.client
                .apply(backcord_core::chat::Event::Voice(voice::State {
                    error: Some(error.into()),
                    ..voice::State::default()
                }));
            let _ = app.sync();
            assert_eq!(told_the_call(&mut app), ["join"], "{error}");
            lounge_heard(&mut app, (true, false, false));
            assert_eq!(told_the_call(&mut app), told, "{says:?}, slept: {slept}");
        }
    }
}

/// BACKCORD ending as the computer wakes, as when the graphics card is lost,
/// keeps the mute: Rejoin Voice and the start on the CPU join muted.
#[test]
fn a_restart_after_a_sleep_joins_again_muted() {
    let (mut app, folder) = lounge_to_join();
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    crate::call::pretend_slept();
    let _ = app.quit();
    crate::sync::keep_lost_call(folder.path());
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert!(kept.lost_call.is_some() && kept.last_voice.is_some());
    for lost in [true, false] {
        let (mut app, _folder) = lounge_to_join();
        app.layout.hushed.clone_from(&kept.hushed);
        if lost {
            app.layout.lost_call.clone_from(&kept.lost_call);
        } else {
            app.layout.last_voice.clone_from(&kept.last_voice);
        }
        app.client.sent.clear();
        let _ = app.sync();
        assert_eq!(told_the_call(&mut app), ["join"], "lost: {lost}");
        lounge_says(&mut app, true, false, false);
        assert!(told_the_call(&mut app).is_empty(), "lost: {lost}");
    }
}

/// A call still to be joined again as the computer slept is joined muted;
/// a sleep in no call mutes nothing, nor does one before an unmuting.
#[test]
fn a_sleep_mutes_only_the_call_it_interrupted() {
    let unmuted = || {
        let (mut app, folder) = lounge_to_join();
        lounge_says(&mut app, true, false, false);
        lounge_says(&mut app, false, false, false);
        (app, folder)
    };
    let joins_unmuted = |app: &App| crate::account::joins(app).0;
    let (mut app, _folder) = unmuted();
    change(&mut app, |state| {
        state.voice = voice::State::default();
        state.rejoining = Some("discord:10:14".into());
    });
    assert!(joins_unmuted(&app));
    crate::call::pretend_slept();
    let _ = app.sync();
    assert!(!joins_unmuted(&app), "about to be joined again");

    let (mut app, _folder) = unmuted();
    change(&mut app, |state| state.voice = voice::State::default());
    crate::call::pretend_slept();
    let _ = app.sync();
    assert!(joins_unmuted(&app), "in no call");

    let (mut app, _folder) = unmuted();
    crate::call::pretend_slept();
    let _ = app.sync();
    assert!(!joins_unmuted(&app));
    lounge_says(&mut app, true, false, false);
    lounge_says(&mut app, false, false, false);
    assert!(joins_unmuted(&app), "unmuted since");
}
