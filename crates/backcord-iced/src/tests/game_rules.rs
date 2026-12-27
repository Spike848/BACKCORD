//! Per-game settings: off unless turned on, in force only while the game
//! runs, and the person's own settings as they were after it.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    backcord_discord::own_activity::Running,
    chat::Alert,
    keybinds::{Action as Bind, Binding, Key, Shortcut},
    stream_worker::{Shareable, Source},
    voice::{self, Command, Resolution, StreamQuality},
};

use super::{calls::in_call, change, present, preview, settings};
use crate::{
    app::{App, Message},
    call::{Event as Call, Listing, Popup, ShareEvent},
    game_rules::{self, Change, GameRule, InputRule, Notices, OverlayRule, StreamRule},
    layout::InputMode,
    settings::{Event, GameEvent, Section},
};

/// The games running, as detection tells them.
fn runs(app: &mut App, games: &[&str]) {
    told(app, 1, games, true);
}

/// What a session tells: the games it knows, and whether it looked yet.
fn told(app: &mut App, session: u64, games: &[&str], looked: bool) {
    let running = Running {
        session,
        games: games.iter().map(|game| (*game).to_owned()).collect(),
        looked,
    };
    let _ = app.update(Message::GameRules(game_rules::Event::Running(running)));
}

/// V talks in push to talk.
fn talk_key() -> Option<Shortcut> {
    let v = iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyV);
    Shortcut::new(vec![Key {
        scancode: crate::keybinds::scancode(v).expect("V's scan code"),
        name: "V".into(),
        trigger: None,
    }])
}

/// Whether calls are in push to talk, Voice's own mode as the layout has it.
fn talks(app: &App) -> bool {
    crate::call_rules::push_to_talk(app.layout.voice.input_mode == InputMode::PushToTalk)
}

/// Toggle VAD's keybind.
fn toggle_mode(app: &mut App) {
    let count = app.keybinds.count;
    let _ = app.update(Message::Keybinds(
        count,
        crate::keybinds::Told::Toggled(Bind::ToggleVoiceMode),
    ));
    let _ = app.sync();
}

/// Whether `layout.json` says an input mode.
fn mode_kept(folder: &tempfile::TempDir) -> bool {
    crate::layout::flush(folder.path());
    std::fs::read_to_string(folder.path().join("layout.json"))
        .unwrap_or_default()
        .contains("\"input_mode\"")
}

fn push_to_talk_rule(app: &mut App) {
    app.layout.voice.push_to_talk_key = talk_key();
    rule(
        app,
        GameRule {
            input: InputRule::PushToTalk,
            ..GameRule::default()
        },
    );
}

/// Per-game settings on, with one rule for Chess.
fn rule(app: &mut App, rule: GameRule) {
    app.layout.prefs.per_game = Some(true);
    app.layout.prefs.per_game_rules = vec![GameRule {
        game: "Chess".into(),
        ..rule
    }];
}

fn alert(call: bool, mention: bool) -> Alert {
    Alert {
        room: "riley".into(),
        title: "Riley".into(),
        body: "Are you there?".into(),
        picture: None,
        call,
        mention,
        relationship: false,
        friend: None,
        event: false,
        notice: None,
        english_body: false,
    }
}

#[test]
fn off_a_game_changes_nothing_and_nothing_is_listened_for() {
    let (mut app, _folder) = preview();
    assert!(game_rules::subscription(&app).is_none(), "off at first");
    app.layout.prefs.per_game = Some(true);
    assert!(
        game_rules::subscription(&app).is_none(),
        "on, with no game chosen"
    );
    rule(
        &mut app,
        GameRule {
            notices: Notices::Nothing,
            voices: 50,
            ..GameRule::default()
        },
    );
    assert!(game_rules::subscription(&app).is_some());
    app.layout.prefs.per_game = Some(false);
    runs(&mut app, &["Chess"]);
    assert!(!game_rules::holds(&app, &alert(false, false)));
    assert_eq!(backcord_core::volume::game(), 1.0);
}

#[test]
fn a_game_holds_back_the_notifications_chosen_for_it() {
    let (mut app, _folder) = preview();
    let held = |app: &App| {
        [(false, false), (false, true), (true, false)]
            .map(|(call, mention)| game_rules::holds(app, &alert(call, mention)))
    };
    rule(
        &mut app,
        GameRule {
            notices: Notices::Mentions,
            ..GameRule::default()
        },
    );
    assert_eq!(held(&app), [false; 3], "it doesn't run");
    runs(&mut app, &["Other", "chess"]);
    assert_eq!(held(&app), [true, false, false], "mentions and calls come");
    assert!(!game_rules::holds_calls(&app));
    app.layout.prefs.per_game_rules[0].notices = Notices::Nothing;
    assert_eq!(held(&app), [true; 3]);
    assert!(game_rules::holds_calls(&app));
    // In the window's corner too.
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    app.client.notify(alert(false, false));
    let _ = app.shell_sync();
    assert!(app.shell.notices.rooms().is_empty(), "held back");
    runs(&mut app, &[]);
    assert_eq!(held(&app), [false; 3], "it closed");
    app.client.notify(alert(false, false));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["riley"]);
}

#[test]
fn voices_and_the_input_mode_follow_the_game_and_come_back() {
    let (mut app, _folder) = preview();
    app.layout.voice.input_mode = InputMode::VoiceActivity;
    rule(
        &mut app,
        GameRule {
            voices: 0,
            input: InputRule::PushToTalk,
            ..GameRule::default()
        },
    );
    runs(&mut app, &["Chess"]);
    assert_eq!(backcord_core::volume::game(), 0.0);
    assert!(
        !game_rules::push_to_talk(false),
        "with no key it would only mute"
    );
    app.layout.voice.push_to_talk_key = talk_key();
    let _ = app.sync();
    assert!(game_rules::push_to_talk(false));
    // Raised, over twice as loud at most.
    app.layout.prefs.per_game_rules[0].voices = u16::MAX;
    let _ = app.sync();
    assert_eq!(
        backcord_core::volume::game(),
        backcord_core::volume::from_slider(200.0)
    );
    runs(&mut app, &[]);
    assert_eq!(backcord_core::volume::game(), 1.0);
    assert!(!game_rules::push_to_talk(false));
    assert_eq!(
        app.layout.voice.input_mode,
        InputMode::VoiceActivity,
        "never changed"
    );
}

#[test]
fn the_overlay_shows_or_goes_for_the_game_alone() {
    let (mut app, _folder, _) = in_call();
    rule(
        &mut app,
        GameRule {
            overlay: OverlayRule::Shown,
            ..GameRule::default()
        },
    );
    let _ = app.sync();
    assert!(app.overlay.id.is_none(), "off in Settings");
    runs(&mut app, &["Chess"]);
    assert!(app.overlay.id.is_some(), "shown for the game");
    runs(&mut app, &[]);
    assert!(app.overlay.id.is_none());
    assert!(!app.layout.overlay.enabled, "Settings' own as it was");

    app.layout.overlay.enabled = true;
    app.layout.prefs.per_game_rules[0].overlay = OverlayRule::Hidden;
    let _ = app.sync();
    assert!(app.overlay.id.is_some());
    // Hidden by its keybind before the game, it's hidden after it too.
    app.overlay.hidden = true;
    runs(&mut app, &["Chess"]);
    assert!(app.overlay.id.is_none(), "gone for the game");
    runs(&mut app, &[]);
    assert!(app.overlay.id.is_some() && app.overlay.hidden);

    // Not where the game's rule turns to showing it, nor where the setting
    // went off and on meanwhile.
    runs(&mut app, &["Chess"]);
    app.layout.prefs.per_game_rules[0].overlay = OverlayRule::Shown;
    let _ = app.sync();
    assert!(app.overlay.id.is_some() && !app.overlay.hidden, "asked for");
    app.layout.prefs.per_game_rules[0].overlay = OverlayRule::Hidden;
    app.overlay.hidden = true;
    let _ = app.sync();
    assert!(app.overlay.id.is_none());
    app.layout.overlay.enabled = false;
    let _ = app.sync();
    app.layout.overlay.enabled = true;
    let _ = app.sync();
    runs(&mut app, &[]);
    assert!(app.overlay.id.is_some() && !app.overlay.hidden, "turned on");
}

/// Two games run: the one that shows says nothing of the microphone or
/// notifications, or less, and the other's still hold.
#[test]
fn of_two_games_the_one_that_holds_back_more_decides() {
    let (mut app, _folder) = preview();
    push_to_talk_rule(&mut app);
    app.layout.prefs.per_game_rules[0].notices = Notices::Nothing;
    app.layout.prefs.per_game_rules.push(GameRule {
        game: "Go".into(),
        notices: Notices::Mentions,
        input: InputRule::VoiceActivity,
        voices: 50,
        ..GameRule::default()
    });
    runs(&mut app, &["Go", "Chess"]);
    assert!(talks(&app));
    assert!(game_rules::holds(&app, &alert(false, true)));
    assert_eq!(
        backcord_core::volume::game(),
        backcord_core::volume::from_slider(50.0)
    );
}

/// Toggle VAD while a game decides turns the mode in force until the game
/// closes, and changes no setting.
#[test]
fn toggle_vad_in_a_game_lasts_as_long_as_the_game() {
    let (mut app, folder, _) = in_call();
    push_to_talk_rule(&mut app);
    runs(&mut app, &["Chess"]);
    assert!(talks(&app));
    toggle_mode(&mut app);
    assert!(!talks(&app), "turned at once");
    toggle_mode(&mut app);
    assert!(talks(&app));
    toggle_mode(&mut app);
    assert_eq!(app.layout.voice.input_mode, InputMode::VoiceActivity);
    assert!(!mode_kept(&folder), "nothing is stored");
    runs(&mut app, &[]);
    assert!(!talks(&app));
    runs(&mut app, &["Chess"]);
    assert!(talks(&app), "the rule's own again");
}

/// The same where Input Mode per Channel decides, until the rule does no
/// more.
#[test]
fn toggle_vad_in_a_channel_with_a_rule_changes_no_setting() {
    use crate::settings::call_rules_page::{CallRules, INPUT_MODE};
    let (mut app, folder, room) = in_call();
    let prefs = &mut app.layout.prefs;
    let key = CallRules::InputModePerChannel.key().to_owned();
    prefs.mp4_on.insert(key.clone(), true);
    prefs
        .mp4_text
        .insert(format!("{INPUT_MODE}{room}"), "ptt".into());
    let _ = app.sync();
    assert!(talks(&app));
    toggle_mode(&mut app);
    assert!(!talks(&app), "turned, and past a sync");
    assert_eq!(app.layout.voice.input_mode, InputMode::VoiceActivity);
    assert!(!mode_kept(&folder));
    app.layout.prefs.mp4_on.insert(key.clone(), false);
    let _ = app.sync();
    app.layout.prefs.mp4_on.insert(key, true);
    let _ = app.sync();
    assert!(talks(&app), "the rule's own again");
    // With nothing deciding, it's the setting that changes.
    app.layout.prefs.mp4_on.clear();
    let _ = app.sync();
    toggle_mode(&mut app);
    assert_eq!(app.layout.voice.input_mode, InputMode::PushToTalk);
    assert!(mode_kept(&folder));
}

/// A game's push to talk stays to the end of the call it ends in, said
/// once; the microphone opens only by hand.
#[test]
fn push_to_talk_outlasts_its_game_to_the_calls_end() {
    let (mut app, folder, _) = in_call();
    push_to_talk_rule(&mut app);
    runs(&mut app, &["Chess"]);
    assert!(!present(&app, "Still in push to talk"));
    runs(&mut app, &[]);
    assert!(talks(&app), "it doesn't open by itself");
    assert!(present(&app, "Still in push to talk"));
    let _ = app.sync();
    assert!(talks(&app));
    toggle_mode(&mut app);
    assert!(!talks(&app), "by hand it does");
    runs(&mut app, &["Chess"]);
    // Another session's start, as after a sign-in, ends the game's too.
    told(&mut app, 2, &[], false);
    told(&mut app, 2, &[], true);
    assert!(talks(&app));
    let _ = crate::call::update(&mut app, Call::Leave);
    let _ = app.sync();
    assert!(!talks(&app), "the next call is as the person has it");
    assert_eq!(app.layout.voice.input_mode, InputMode::VoiceActivity);
    assert!(!mode_kept(&folder));
}

/// A call that drops and is joined again by Anti-Disconnect is the same call:
/// push to talk stays, a game's and one Toggle VAD put over the channel's.
#[test]
fn push_to_talk_outlasts_a_call_that_drops_and_comes_back() {
    use crate::settings::call_rules_page::{CallRules, INPUT_MODE};
    let drops_and_returns = |app: &mut App, room: &str| {
        let before = app.client.state().voice.clone();
        change(app, |state| {
            state.voice = voice::State::default();
            state.rejoining = Some(room.to_owned());
        });
        assert!(talks(app), "while it waits");
        let _ = app.sync();
        assert!(talks(app), "however long");
        change(app, |state| {
            state.voice = before;
            state.rejoining = None;
        });
        assert!(talks(app), "back in it");
    };
    let (mut app, _folder, room) = in_call();
    push_to_talk_rule(&mut app);
    runs(&mut app, &["Chess"]);
    runs(&mut app, &[]);
    assert!(talks(&app));
    drops_and_returns(&mut app, &room);
    let _ = crate::call::update(&mut app, Call::Leave);
    let _ = app.sync();
    assert!(!talks(&app), "left, it's over");

    let (mut app, _folder, room) = in_call();
    let prefs = &mut app.layout.prefs;
    prefs
        .mp4_on
        .insert(CallRules::InputModePerChannel.key().to_owned(), true);
    prefs
        .mp4_text
        .insert(format!("{INPUT_MODE}{room}"), "voice".into());
    let _ = app.sync();
    assert!(!talks(&app));
    toggle_mode(&mut app);
    assert!(talks(&app));
    drops_and_returns(&mut app, &room);
}

/// A call joined again at the start sends nothing in voice activity before
/// the first look for games, which isn't waited for forever.
#[test]
fn a_call_waits_in_push_to_talk_for_the_first_look() {
    let (mut app, _folder, _) = in_call();
    push_to_talk_rule(&mut app);
    let starts = |app: &mut App| {
        app.game_rules = Default::default();
        let _ = app.sync();
    };
    starts(&mut app);
    assert!(talks(&app));
    told(&mut app, 1, &[], false);
    assert!(talks(&app), "it hasn't looked yet");
    told(&mut app, 1, &["Chess"], true);
    assert!(talks(&app), "found");
    // None found: the person's own mode.
    let _ = crate::call::update(&mut app, Call::Leave);
    runs(&mut app, &[]);
    starts(&mut app);
    assert!(talks(&app));
    told(&mut app, 1, &[], true);
    assert!(!talks(&app));
    // It never looks.
    starts(&mut app);
    app.client.app.state.discord_online = true;
    app.client.app.state.discord_show_game = true;
    let _ = app.sync();
    assert!(talks(&app));
    let _ = app.update(Message::GameRules(game_rules::Event::Waited(7)));
    assert!(talks(&app), "another wait's end");
    let _ = app.update(Message::GameRules(game_rules::Event::Waited(1)));
    assert!(!talks(&app));
    // Nor is anything waited for with the game not shared, or no such rule.
    app.client.app.state.discord_show_game = false;
    starts(&mut app);
    assert!(!talks(&app));
    app.client.app.state.discord_show_game = true;
    app.layout.prefs.per_game_rules[0].input = InputRule::VoiceActivity;
    starts(&mut app);
    assert!(!talks(&app));
}

/// A chat window holds its own call: push to talk's keybinds stay in it,
/// and so do the games' rules.
#[test]
fn a_chat_window_keeps_the_rules_and_the_keys_that_talk() {
    let mut layout = crate::layout::Layout::default();
    let binding = |id, action| Binding {
        id,
        action,
        keys: talk_key(),
        disabled: false,
    };
    layout.keybinds = vec![binding(1, Bind::PushToTalk), binding(2, Bind::ToggleMute)];
    layout.prefs.per_game = Some(true);
    layout.prefs.per_game_rules = vec![GameRule::default()];
    crate::chatwin::set_child(Some("riley"));
    let layout = crate::chatwin::layout(layout);
    crate::chatwin::set_child(None);
    assert_eq!(layout.keybinds.len(), 1);
    assert!(game_rules::has_talk_key(&layout));
    assert_eq!(layout.prefs.per_game, Some(true));
    assert_eq!(layout.prefs.per_game_rules.len(), 1);
}

/// Go Live opens with the game's preset; the stream over, the person's own
/// quality is back.
#[test]
fn a_games_preset_is_lent_to_the_stream_and_given_back() {
    let (mut app, _folder, _) = in_call();
    let own = StreamQuality {
        resolution: Resolution::Source,
        fps: 15,
        high_quality: true,
        cursor: false,
    };
    app.client
        .dispatch(Action::Voice(Command::StreamQuality(own)));
    rule(
        &mut app,
        GameRule {
            stream: StreamRule::Game,
            ..GameRule::default()
        },
    );
    let offered = |app: &mut App| {
        let _ = crate::call::update(app, Call::Open(Popup::Share));
        let count = app.call.share_listing.expect("listing");
        let listing = Listing(vec![Shareable {
            source: Source::Display(1),
            title: "Entire screen".into(),
        }]);
        let _ = crate::call::update(
            app,
            Call::Share(ShareEvent::Listed(count, Arc::new(listing))),
        );
        app.call.share.as_ref().expect("the share window").quality
    };
    assert_eq!(offered(&mut app), own, "the game doesn't run");
    let _ = crate::call::update(&mut app, Call::Open(Popup::Share));
    runs(&mut app, &["Chess"]);
    let game = offered(&mut app);
    assert_eq!((game.resolution, game.fps), (Resolution::P1080, 60));
    assert!(
        !game.high_quality && !game.cursor,
        "the pointer's as chosen"
    );
    // It goes live, and ends.
    game_rules::going_live(&mut app);
    change(&mut app, |state| {
        state.voice.quality = game;
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    runs(&mut app, &[]);
    assert_eq!(
        app.client.state().voice.quality,
        game,
        "the stream going on keeps it"
    );
    change(&mut app, |state| state.voice.sharing = None);
    assert_eq!(app.client.state().voice.quality, own);
}

/// A stream that never went live gives the preset back at once, and a
/// quality chosen by hand meanwhile stays.
#[test]
fn a_preset_isnt_kept_past_a_stream_that_didnt_start() {
    let (mut app, _folder, _) = in_call();
    let own = StreamQuality {
        resolution: Resolution::Source,
        fps: 15,
        high_quality: true,
        cursor: true,
    };
    app.client
        .dispatch(Action::Voice(Command::StreamQuality(own)));
    rule(
        &mut app,
        GameRule {
            stream: StreamRule::Game,
            ..GameRule::default()
        },
    );
    runs(&mut app, &["Chess"]);
    let lent = game_rules::offered(&mut app);
    assert_ne!(lent, own);
    game_rules::going_live(&mut app);
    let _ = app.sync();
    // The call's answer: the quality it was asked for, and no stream.
    change(&mut app, |state| {
        state.voice.quality = lent;
        state.voice.error = Some("Could not start sharing.".into());
    });
    assert_eq!(app.client.state().voice.quality, own);
    let mine = StreamQuality { fps: 30, ..own };
    let _ = crate::call::update(&mut app, Call::LiveQuality(mine));
    change(&mut app, |state| {
        state.voice = voice::State {
            quality: state.voice.quality,
            ..voice::State::default()
        }
    });
    assert_eq!(app.client.state().voice.quality, mine);

    // Chosen before the call answers.
    let (mut app, _folder, _) = in_call();
    rule(
        &mut app,
        GameRule {
            stream: StreamRule::Game,
            ..GameRule::default()
        },
    );
    runs(&mut app, &["Chess"]);
    let _ = game_rules::offered(&mut app);
    game_rules::going_live(&mut app);
    let _ = crate::call::update(&mut app, Call::LiveQuality(mine));
    let _ = app.sync();
    assert_eq!(app.client.state().voice.quality, mine);
}

#[test]
fn settings_add_change_and_take_out_a_games_rule() {
    let (mut app, folder) = preview();
    let game = |app: &mut App, event| {
        let _ = app.update(Message::Settings(Event::Game(event)));
    };
    settings::open(&mut app, Section::Games);
    app.shell.frame.height = 9000.0;
    crate::window_bar::fit_window(&mut app);
    assert!(present(&app, "Per-game settings"));
    assert!(!present(&app, "Edit"), "off");
    game(&mut app, GameEvent::PerGame(true));
    game(&mut app, GameEvent::AddRule(" Chess ".into()));
    game(&mut app, GameEvent::AddRule("chess".into()));
    assert_eq!(app.layout.prefs.per_game_rules.len(), 1, "once");
    assert!(present(&app, "Only mentions and calls"), "open once added");
    game(
        &mut app,
        GameEvent::Rule(0, Change::Notices(Notices::Mentions.index())),
    );
    game(&mut app, GameEvent::Rule(0, Change::Voices(60, false)));
    assert_eq!(
        settings::stored(&folder)["per_game_rules"][0]["voices"],
        100,
        "not while it's dragged"
    );
    game(&mut app, GameEvent::Rule(0, Change::Voices(60, true)));
    let own = settings::stored(&folder);
    assert_eq!(own["per_game"], true);
    assert_eq!(own["per_game_rules"][0]["game"], "Chess");
    assert_eq!(own["per_game_rules"][0]["notices"], "mentions");
    assert_eq!(own["per_game_rules"][0]["voices"], 60);
    // The game running writes nothing: a crash then has nothing to undo.
    runs(&mut app, &["Chess"]);
    assert_eq!(settings::stored(&folder), own);
    runs(&mut app, &[]);
    game(&mut app, GameEvent::OpenRule(None));
    assert!(present(&app, "Edit"));
    // Past the list's end nothing happens.
    game(&mut app, GameEvent::Rule(7, Change::Input(1)));
    game(&mut app, GameEvent::RemoveRule(7));
    game(&mut app, GameEvent::RemoveRule(0));
    assert!(app.layout.prefs.per_game_rules.is_empty());
    game(&mut app, GameEvent::AddRule("Chess".into()));
    let _ = app.update(Message::Settings(Event::ResetPage(Section::Games)));
    let prefs = &app.layout.prefs;
    assert!(prefs.per_game.is_none() && prefs.per_game_rules.is_empty());
    let kept = settings::stored(&folder);
    assert!(kept["per_game"].is_null() && kept["per_game_rules"].is_null());
}
