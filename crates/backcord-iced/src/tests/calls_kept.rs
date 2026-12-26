//! The microphone's mute and the call itself, kept across a restart, a lost
//! graphics card, a chat window and the computer's sleep.

use backcord_core::{application::Action, voice};

use super::{calls::in_call, change, shows};
use crate::{app::App, call::Event};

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

/// While Anti-Disconnect waits to join again the dock says so, and its button
/// or the keybind that disconnects ends the wait.
#[test]
fn the_dock_says_a_call_is_joined_again_and_stops_it() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let stops: [fn(&mut App); 2] = [
        |app| {
            let _ = crate::call::update(app, Event::DismissError);
        },
        |app| {
            let told = Told::Toggled(Bind::DisconnectVoice);
            let count = app.keybinds.count;
            let _ = app.update(crate::app::Message::Keybinds(count, told));
        },
    ];
    for stop in stops {
        let (mut app, _folder) = lounge_to_join();
        change(&mut app, |state| {
            state.voice = voice::State::default();
            state.rejoining = Some("discord:10:14".into());
        });
        assert!(super::present(&app, "Reconnecting voice..."));
        assert!(super::present(&app, "Stop reconnecting"));
        stop(&mut app);
        let _ = app.sync();
        assert!(app.client.state().rejoining.is_none());
        assert!(!super::present(&app, "Stop reconnecting"));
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

/// Call Sleep Timer on, as its card in Plugins turns it on.
fn sleep_timer_on(app: &mut App) {
    use crate::settings::call_rules_page::CallRules;
    app.layout
        .prefs
        .mp4_on
        .insert(CallRules::SleepTimer.key().to_owned(), true);
}

fn sleep_timer_looks(app: &mut App) {
    let _ = app.update(crate::app::Message::CallRules(
        crate::call_rules::Event::Tick,
    ));
}

/// Call Sleep Timer and Leave when alone leave the call of an event this
/// account may end without asking whether to: the call went on behind the
/// question while the notice said it was left.
#[test]
fn a_call_left_by_itself_doesnt_ask_about_its_event() {
    use backcord_core::backcord_discord::ready::{self, permission};
    use backcord_core::chat::Command as Sent;
    let hosting = || {
        let may = permission::CONNECT | permission::SPEAK | permission::MANAGE_EVENTS;
        let (mut app, folder) = super::server::discord_server(may, |server, _| {
            let quiz = serde_json::json!({"id": "50", "name": "Quiz", "status": 2,
                "scheduled_start_time": "2030-01-01T10:00:00+00:00", "entity_type": 2,
                "channel_id": "14", "creator_id": "2", "user_count": 4});
            server.put_events(ready::ScheduledEvent::parse(&quiz).into_iter().collect());
        });
        lounge_says(&mut app, true, false, false);
        app.client.sent.clear();
        (app, folder)
    };
    let left = |app: &App| {
        app.client
            .sent
            .iter()
            .any(|command| matches!(command, Sent::Voice(voice::Command::Leave)))
    };

    let (mut app, _folder) = hosting();
    app.client.dispatch(Action::Voice(voice::Command::Leave));
    assert!(
        !left(&app) && app.client.state().end_event.is_some(),
        "by hand"
    );

    let (mut app, _folder) = hosting();
    app.layout.prefs.leave_alone_after = 5;
    app.shell.alone = Some(7);
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::AloneLeave(
        7,
    )));
    assert!(
        left(&app) && app.client.state().end_event.is_none(),
        "alone"
    );

    let (mut app, _folder) = hosting();
    sleep_timer_on(&mut app);
    crate::call_rules::time_is_up("discord:10:14");
    sleep_timer_looks(&mut app);
    assert!(
        left(&app) && app.client.state().end_event.is_none(),
        "timer"
    );
}

/// A call that drops and is joined again keeps its Sleep Timer, here
/// stopped by hand; it used to start again from the whole time.
#[test]
fn a_call_joined_again_keeps_its_sleep_timer() {
    use crate::call_rules::{stop_timer, timer_left};
    let (mut app, _folder) = lounge_to_join();
    sleep_timer_on(&mut app);
    lounge_says(&mut app, true, false, false);
    sleep_timer_looks(&mut app);
    assert!(timer_left().is_some(), "it runs");
    stop_timer();
    change(&mut app, |state| {
        state.voice = voice::State::default();
        state.rejoining = Some("discord:10:14".into());
    });
    sleep_timer_looks(&mut app);
    change(&mut app, |state| state.rejoining = None);
    lounge_says(&mut app, true, false, false);
    sleep_timer_looks(&mut app);
    assert!(timer_left().is_none(), "the same call");
    // Left, the next one is timed anew.
    change(&mut app, |state| state.voice = voice::State::default());
    sleep_timer_looks(&mut app);
    lounge_says(&mut app, true, false, false);
    sleep_timer_looks(&mut app);
    assert!(timer_left().is_some());
}
