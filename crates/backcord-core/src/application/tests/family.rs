//! Family Center: read while its page is open and dropped with it, a code
//! shown on a press and never to a stream, and each change asked first.

use super::*;
use crate::application::FamilyInput;
use crate::chat::{
    FamilyAnswer, FamilyAsk, FamilyChange, FamilyCode, FamilyEntry, FamilyFailure, FamilyLink,
    FamilyLinkState, FamilyOverview,
};

fn input(app: &mut Application, input: FamilyInput) -> Vec<Effect> {
    app.dispatch(Action::Family(input))
}

fn asked(effects: &[Effect]) -> Option<&FamilyAsk> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Family(ask)))] => Some(ask),
        _ => None,
    }
}

/// The page opened, with its serial.
fn opened(app: &mut Application) -> u64 {
    let effects = input(app, FamilyInput::Open);
    match asked(&effects) {
        Some(FamilyAsk::Overview { serial }) => *serial,
        other => panic!("{other:?}"),
    }
}

fn overview() -> FamilyOverview {
    FamilyOverview {
        links: vec![FamilyLink {
            other: FamilyEntry {
                id: "2".into(),
                name: "Teen".into(),
                picture: None,
            },
            parent: true,
            state: FamilyLinkState::Connected,
            since: None,
        }],
        week: None,
    }
}

fn read(app: &mut Application, serial: u64) -> Vec<Effect> {
    app.apply(Event::Family(FamilyAnswer::Overview {
        serial,
        result: Ok(overview()),
    }))
}

fn code(app: &mut Application, serial: u64, expires: u64) {
    app.apply(Event::Family(FamilyAnswer::Code {
        serial,
        result: Ok(FamilyCode {
            code: "SECRET".into(),
            expires,
        }),
    }));
}

#[test]
fn closing_drops_it_and_a_late_answer_too() {
    let mut app = discord_server();
    let first = opened(&mut app);
    read(&mut app, first);
    assert!(app.state.family.overview.value.is_some());
    input(&mut app, FamilyInput::Close);
    assert!(app.state.family.overview.value.is_none());
    read(&mut app, first);
    assert!(app.state.family.overview.value.is_none(), "closed");
    let second = opened(&mut app);
    assert_ne!(first, second);
    read(&mut app, first);
    assert!(
        app.state.family.overview.value.is_none(),
        "another opening's"
    );
    assert!(app.state.family.overview.loading);
}

#[test]
fn a_change_during_a_read_reads_once_more_and_none_while_closed() {
    let mut app = discord_server();
    let changed = |app: &mut Application| app.apply(Event::Family(FamilyAnswer::Changed));
    assert!(changed(&mut app).is_empty(), "closed");
    let serial = opened(&mut app);
    assert!(changed(&mut app).is_empty());
    assert_eq!(
        asked(&read(&mut app, serial)),
        Some(&FamilyAsk::Overview { serial })
    );
    assert!(read(&mut app, serial).is_empty());
}

#[test]
fn a_refusal_is_told_from_a_failure() {
    let mut app = discord_server();
    let serial = opened(&mut app);
    let fail = |app: &mut Application, refused| {
        app.apply(Event::Family(FamilyAnswer::Overview {
            serial,
            result: Err(FamilyFailure {
                why: "no".into(),
                refused,
            }),
        }));
    };
    fail(&mut app, true);
    assert!(app.state.family.refused);
    input(&mut app, FamilyInput::Load);
    fail(&mut app, false);
    assert!(!app.state.family.refused);
    assert_eq!(app.state.family.overview.error.as_deref(), Some("no"));
}

#[test]
fn a_code_shows_on_a_press_until_hidden_or_expired() {
    let mut app = discord_server();
    let serial = opened(&mut app);
    code(&mut app, serial, 9);
    assert!(app.state.family.code.is_none(), "nobody pressed");
    let effects = input(&mut app, FamilyInput::ShowCode);
    assert_eq!(asked(&effects), Some(&FamilyAsk::Code { serial }));
    code(&mut app, serial, 9);
    assert!(app.state.family.code.is_some());
    assert!(!format!("{:?}", app.state.family).contains("SECRET"));
    let expired = |app: &mut Application, expires| {
        app.apply(Event::Family(FamilyAnswer::CodeExpired { expires }));
    };
    expired(&mut app, 8);
    assert!(app.state.family.code.is_some(), "an older one's end");
    expired(&mut app, 9);
    assert!(app.state.family.code.is_none());
    input(&mut app, FamilyInput::ShowCode);
    input(&mut app, FamilyInput::HideCode);
    code(&mut app, serial, 10);
    assert!(app.state.family.code.is_none(), "hidden before it came");
}

#[test]
fn a_shared_screen_never_has_the_code() {
    let mut app = discord_server();
    let serial = opened(&mut app);
    input(&mut app, FamilyInput::ShowCode);
    code(&mut app, serial, 9);
    let frames = Arc::new(crate::frames::Frames::create(2, 2).unwrap());
    app.apply(Event::Voice(voice::State {
        phase: voice::Phase::Connected,
        sharing: Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames,
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        }),
        ..Default::default()
    }));
    assert!(app.state.family.code.is_none());
    assert!(input(&mut app, FamilyInput::ShowCode).is_empty());
    assert!(app.state.family.code_error.is_some());
}

#[test]
fn each_change_is_asked_first_and_the_links_are_read_after() {
    let mut app = discord_server();
    let serial = opened(&mut app);
    read(&mut app, serial);
    assert!(input(&mut app, FamilyInput::Confirm).is_empty());
    let unlink = FamilyChange::Unlink("2".into());
    assert!(input(&mut app, FamilyInput::Ask(Some(unlink.clone()))).is_empty());
    let effects = input(&mut app, FamilyInput::Confirm);
    assert_eq!(
        asked(&effects),
        Some(&FamilyAsk::Change {
            serial,
            change: unlink
        })
    );
    assert!(input(&mut app, FamilyInput::Confirm).is_empty(), "once");
    app.apply(Event::Family(FamilyAnswer::Change {
        serial,
        result: Err("no".into()),
    }));
    assert_eq!(app.state.family.error.as_deref(), Some("no"));
    assert!(app.state.family.asking.is_some());
    input(&mut app, FamilyInput::Confirm);
    let effects = app.apply(Event::Family(FamilyAnswer::Change {
        serial,
        result: Ok(()),
    }));
    assert_eq!(asked(&effects), Some(&FamilyAsk::Overview { serial }));
    assert!(app.state.family.asking.is_none());
}

#[test]
fn a_request_goes_only_with_a_family_centers_link() {
    let mut app = discord_server();
    opened(&mut app);
    let write = |app: &mut Application, link: &str| {
        input(app, FamilyInput::WriteLink(link.into()));
        input(app, FamilyInput::AskRequest);
    };
    write(&mut app, "https://discord.com/invite/abc");
    assert!(app.state.family.asking.is_none());
    assert!(app.state.family.link_error.is_some());
    write(
        &mut app,
        "https://discord.com/feature/family-center/my-family/42/abc",
    );
    assert_eq!(
        app.state.family.asking,
        Some(FamilyChange::Request {
            teen: "42".into(),
            code: "abc".into()
        })
    );
}

#[test]
fn unlinking_the_account_drops_it() {
    let mut app = discord_server();
    let serial = opened(&mut app);
    read(&mut app, serial);
    app.apply(Event::DiscordUnlinked);
    assert!(app.state.family.overview.value.is_none());
    read(&mut app, serial);
    assert!(app.state.family.overview.value.is_none());
}
