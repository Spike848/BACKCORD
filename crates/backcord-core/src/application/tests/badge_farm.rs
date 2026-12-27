//! BadgeFarmer: Game Time that ran before a restart or a crash starts again
//! once the badges are read, and stays off once stopped.

use super::*;
use crate::application::FarmInput;
use crate::badge_farm::{AltNote, FarmAnswer, FarmAsk, FarmLedger};
use crate::chat::DiscordCommand;

fn time_asked(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::BadgeFarm(
                FarmAsk::Time { .. }
            )))
        )
    })
}

/// BadgeFarmer turned on, as at startup, and the badges read with `ledger`.
fn loaded(ledger: FarmLedger) -> (Application, Vec<Effect>) {
    let mut app = connected();
    app.dispatch(Action::BadgeFarm(FarmInput::Enable(true)));
    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Loaded {
        user: "1".into(),
        progress: Box::new(Ok(Default::default())),
        ledger: Some(ledger),
    }));
    (app, effects)
}

/// A ledger that couldn't be read yet was taken for none, and a new one kept
/// in its place.
#[test]
fn a_ledger_not_read_yet_is_waited_for() {
    let mut app = connected();
    app.dispatch(Action::BadgeFarm(FarmInput::Enable(true)));
    let progress = || Box::new(Ok(Default::default()));
    app.apply(Event::BadgeFarm(FarmAnswer::Unread(progress())));
    let farm = &app.state.badge_farm;
    assert!(farm.progress.is_some() && !farm.loading);
    for input in [FarmInput::Slots(3), FarmInput::StartTime] {
        let effects = app.dispatch(Action::BadgeFarm(input));
        assert!(effects.is_empty(), "nothing is kept nor starts");
    }
    // It comes, and goes on as it was.
    let kept = FarmLedger {
        live_ms: 7_200_000,
        time_running: true,
        ..FarmLedger::new("1")
    };
    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Loaded {
        user: "1".into(),
        progress: progress(),
        ledger: Some(kept),
    }));
    assert!(time_asked(&effects));
    assert_eq!(app.state.badge_farm.ledger.live_ms, 7_200_000);
}

#[test]
fn game_time_starts_again_after_a_restart() {
    let (mut app, effects) = loaded(FarmLedger {
        time_running: true,
        ..FarmLedger::new("1")
    });
    assert!(time_asked(&effects));
    assert!(app.state.badge_farm.run.is_some());

    app.dispatch(Action::BadgeFarm(FarmInput::Stop));
    assert!(
        !app.state.badge_farm.ledger.time_running,
        "stopped by hand, it stays off"
    );
}

#[test]
fn game_time_that_wasnt_running_stays_off() {
    let (app, effects) = loaded(FarmLedger::new("1"));
    assert!(!time_asked(&effects));
    assert!(app.state.badge_farm.run.is_none());
}

#[test]
fn starting_game_time_remembers_it() {
    let (mut app, _) = loaded(FarmLedger::new("1"));
    app.dispatch(Action::BadgeFarm(FarmInput::StartTime));
    assert!(app.state.badge_farm.ledger.time_running);
}

#[test]
fn a_failed_game_time_run_stays_off_and_a_sync_never_restarts_it() {
    let (mut app, _) = loaded(FarmLedger {
        time_running: true,
        ..FarmLedger::new("1")
    });
    app.apply(Event::BadgeFarm(FarmAnswer::Ended {
        reached: false,
        words: "Stopped after 5 refusals in a row".into(),
    }));
    assert!(
        !app.state.badge_farm.ledger.time_running,
        "a failed run isn't running any more"
    );

    // Running again, then read again by Sync: no second run is asked for.
    app.dispatch(Action::BadgeFarm(FarmInput::StartTime));
    app.state.badge_farm.run = None;
    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Loaded {
        user: "1".into(),
        progress: Box::new(Ok(Default::default())),
        ledger: None,
    }));
    assert!(!time_asked(&effects));
}

/// In a call of a server, with the watching account picked.
fn streaming() -> Application {
    let (mut app, _) = loaded(FarmLedger {
        stream_alt: "2".into(),
        ..FarmLedger::new("1")
    });
    app.state.voice.phase = voice::Phase::Connected;
    app.state.voice.room = Some(crate::discord::room_id("10", "20"));
    app
}

fn alt_run(effects: &[Effect]) -> Option<u64> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::BadgeFarm(FarmAsk::AltStart {
            run,
            ..
        }))) => Some(*run),
        _ => None,
    })
}

fn stops_live(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Backend(Command::Voice(voice::Command::StopLive))
        )
    })
}

fn live(frames: &std::sync::Arc<crate::frames::Frames>) -> Option<voice::Sharing> {
    Some(voice::Sharing {
        phase: voice::SharePhase::Live,
        frames: frames.clone(),
        viewers: vec![],
        blurred: false,
        showing: Default::default(),
    })
}

#[test]
fn a_late_end_from_a_stopped_watcher_leaves_the_new_one_alone() {
    let mut app = streaming();
    let first = alt_run(&app.dispatch(Action::BadgeFarm(FarmInput::StartStream))).expect("asked");
    app.dispatch(Action::BadgeFarm(FarmInput::StopStream));
    let second = alt_run(&app.dispatch(Action::BadgeFarm(FarmInput::StartStream))).expect("asked");
    assert_ne!(first, second);
    assert!(app.state.badge_farm.blank_live);

    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Alt {
        run: first,
        note: AltNote::Ended(None),
    }));
    assert!(!stops_live(&effects));
    assert_eq!(app.state.badge_farm.alt, Some(AltNote::Connecting));
    assert!(app.state.badge_farm.blank_live);

    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Alt {
        run: second,
        note: AltNote::Ended(None),
    }));
    assert!(stops_live(&effects));
}

#[test]
fn stopping_leaves_the_persons_own_stream_alone() {
    let mut app = streaming();
    app.dispatch(Action::BadgeFarm(FarmInput::StartStream));
    let blank = std::sync::Arc::new(crate::frames::Frames::create(2, 2).unwrap());
    app.state.voice.sharing = live(&blank);
    app.apply(Event::BadgeFarm(FarmAnswer::Alt {
        run: app.state.badge_farm.alt_run,
        note: AltNote::Watching("alt".into()),
    }));
    assert!(app.state.badge_farm.blank_live);
    // A drop the call gets over doesn't forget it.
    app.state.voice.phase = voice::Phase::Reconnecting;
    assert!(app.blank_still_live());
    app.state.voice.phase = voice::Phase::Connected;

    // The blank stream ended, and the person went live themselves.
    app.state.voice.sharing = None;
    let own = std::sync::Arc::new(crate::frames::Frames::create(2, 2).unwrap());
    app.state.voice.sharing = live(&own);
    let effects = app.dispatch(Action::BadgeFarm(FarmInput::StopStream));
    assert!(!stops_live(&effects));

    // Left the call: nothing of it is live any more.
    app.state.voice.sharing = None;
    app.dispatch(Action::BadgeFarm(FarmInput::StartStream));
    assert!(app.state.badge_farm.blank_live);
    app.state.voice.phase = voice::Phase::Disconnected;
    let effects = app.dispatch(Action::BadgeFarm(FarmInput::StopStream));
    assert!(!stops_live(&effects));
    assert!(!app.state.badge_farm.blank_live);
}

#[test]
fn a_captcha_for_the_watcher_opens_in_the_browser() {
    let mut app = streaming();
    app.dispatch(Action::BadgeFarm(FarmInput::StartStream));
    let page = "http://127.0.0.1:1/captcha/x".to_owned();
    let effects = app.apply(Event::BadgeFarm(FarmAnswer::Alt {
        run: app.state.badge_farm.alt_run,
        note: AltNote::Captcha("alt".into(), page.clone()),
    }));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::OpenPage(opened) if *opened == page))
    );
}
