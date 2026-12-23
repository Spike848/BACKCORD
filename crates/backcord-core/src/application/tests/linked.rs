//! Connections and Authorized Apps: each list read as its page shows, a
//! choice shown changed at once and put back when Discord refuses, linking
//! a service through its page and reading the list again on focus, and
//! removing after asking.

use super::*;
use crate::application::{LinkedInput, Unlink};
use crate::chat::{AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedAnswer, LinkedAsk};

fn input(app: &mut Application, input: LinkedInput) -> Vec<Effect> {
    app.dispatch(Action::Linked(input))
}

fn asked(effects: &[Effect]) -> Option<&LinkedAsk> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Linked(ask)))] => Some(ask),
        _ => None,
    }
}

fn steam() -> LinkedAccount {
    LinkedAccount {
        kind: "steam".into(),
        id: "7".into(),
        name: "alice".into(),
        verified: true,
        revoked: false,
        visible: true,
        metadata_visible: None,
        show_activity: Some(false),
        friend_sync: None,
    }
}

#[test]
fn reads_connections_once_and_puts_a_refused_choice_back() {
    let mut app = discord_server();
    let effects = input(&mut app, LinkedInput::LoadConnections);
    assert_eq!(asked(&effects), Some(&LinkedAsk::Connections));
    assert!(
        input(&mut app, LinkedInput::LoadConnections).is_empty(),
        "one read at a time"
    );
    app.apply(Event::Linked(LinkedAnswer::Connections(Ok(vec![steam()]))));
    let effects = input(
        &mut app,
        LinkedInput::Set {
            kind: "steam".into(),
            id: "7".into(),
            setting: ConnectionSetting::ShowActivity,
            on: true,
        },
    );
    assert!(matches!(
        asked(&effects),
        Some(LinkedAsk::Set {
            on: true,
            setting: ConnectionSetting::ShowActivity,
            ..
        })
    ));
    let shown = |app: &Application| app.state.linked.connections.value.clone().unwrap();
    assert_eq!(shown(&app)[0].show_activity, Some(true), "at once");
    app.apply(Event::Linked(LinkedAnswer::Set {
        kind: "steam".into(),
        id: "7".into(),
        setting: ConnectionSetting::ShowActivity,
        on: true,
        result: Err("no".into()),
    }));
    assert_eq!(shown(&app)[0].show_activity, Some(false), "put back");
    assert_eq!(app.state.linked.notice.as_deref(), Some("no"));
    app.apply(Event::Linked(LinkedAnswer::Connections(Err("down".into()))));
    assert_eq!(app.state.linked.connections.error.as_deref(), Some("down"));
    assert_eq!(shown(&app).len(), 1, "the list read before stays");
}

#[test]
fn the_open_rooms_draft_is_read_again_on_focus() {
    let mut app = discord_server();
    app.state.discord_linked = true;
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    let reads = |effects: Vec<Effect>| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::DraftAgain { room }))
                    if room == "discord:10:11"
            )
        })
    };
    assert!(!reads(app.dispatch(Action::WindowFocused(false))));
    assert!(reads(app.dispatch(Action::WindowFocused(true))));
}

#[test]
fn links_a_service_in_the_browser_and_reads_the_list_again_on_focus() {
    let mut app = discord_server();
    let effects = input(&mut app, LinkedInput::Connect("twitch".into()));
    assert_eq!(asked(&effects), Some(&LinkedAsk::Connect("twitch".into())));
    let effects = app.apply(Event::Linked(LinkedAnswer::Connect {
        kind: "twitch".into(),
        result: Ok("https://example.org/twitch".into()),
    }));
    assert!(matches!(
        effects.as_slice(),
        [Effect::OpenPage(page)] if page == "https://example.org/twitch"
    ));
    assert!(
        !app.dispatch(Action::WindowFocused(false))
            .iter()
            .any(|effect| asked(std::slice::from_ref(effect)).is_some())
    );
    let effects = app.dispatch(Action::WindowFocused(true));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Linked(
                LinkedAsk::Connections
            )))
        )),
        "read again as the window came back"
    );
    assert!(app.state.linked.connecting.is_none());
}

#[test]
fn asks_before_deauthorizing_and_removes_the_app_once_done() {
    let mut app = discord_server();
    let _ = input(&mut app, LinkedInput::LoadApps);
    app.apply(Event::Linked(LinkedAnswer::Apps(Ok(vec![AuthorizedApp {
        id: "9".into(),
        name: "Bot".into(),
        description: None,
        icon: None,
        scopes: vec!["identify".into()],
        authorized: None,
    }]))));
    assert!(
        input(&mut app, LinkedInput::Confirm).is_empty(),
        "nothing asked yet"
    );
    let _ = input(
        &mut app,
        LinkedInput::Ask(Some(Unlink::App {
            id: "9".into(),
            name: "Bot".into(),
        })),
    );
    let effects = input(&mut app, LinkedInput::Confirm);
    assert_eq!(asked(&effects), Some(&LinkedAsk::Deauthorize("9".into())));
    assert!(input(&mut app, LinkedInput::Ask(None)).is_empty());
    assert!(
        app.state.linked.asking.is_some(),
        "kept while Discord answers"
    );
    app.apply(Event::Linked(LinkedAnswer::Deauthorized {
        id: "9".into(),
        result: Ok(()),
    }));
    assert!(app.state.linked.asking.is_none());
    assert_eq!(app.state.linked.apps.value.as_deref(), Some(&[][..]));
}
