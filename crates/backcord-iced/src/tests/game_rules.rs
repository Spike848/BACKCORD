//! Per-game settings: off unless turned on, in force only while the game
//! runs, and the person's own settings as they were after it.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    chat::Alert,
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
    let games: Arc<[String]> = games.iter().map(|game| (*game).to_owned()).collect();
    let _ = app.update(Message::GameRules(game_rules::Event::Running(games)));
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
    let v = iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyV);
    app.layout.voice.push_to_talk_key =
        backcord_core::keybinds::Shortcut::new(vec![backcord_core::keybinds::Key {
            scancode: crate::keybinds::scancode(v).expect("V's scan code"),
            name: "V".into(),
            trigger: None,
        }]);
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
