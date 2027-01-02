//! Connections and Authorized Apps: each list read as its page shows, a
//! choice shown changed at once and put back when Discord refuses, linking
//! a service through its page and reading the list again on focus, and
//! removing after asking.

use super::*;
use crate::application::{Adding, LinkedInput, Unlink};
use crate::chat::{
    AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedAnswer, LinkedAsk, LinkedServer,
};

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
        servers: vec![],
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
    assert_eq!(
        asked(&effects),
        Some(&LinkedAsk::Connect {
            kind: "twitch".into(),
            handle: None
        })
    );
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

/// Bluesky and Mastodon have no one page: whose it is goes first.
#[test]
fn a_handle_is_asked_before_its_page_opens() {
    let mut app = discord_server();
    assert!(input(&mut app, LinkedInput::Connect("bluesky".into())).is_empty());
    assert!(matches!(
        &app.state.linked.adding,
        Some(Adding::Handle { kind, typed }) if kind == "bluesky" && typed.is_empty()
    ));
    assert!(
        input(&mut app, LinkedInput::Next).is_empty(),
        "nothing typed yet"
    );
    let _ = input(&mut app, LinkedInput::Type(" alice.bsky.social ".into()));
    let effects = input(&mut app, LinkedInput::Next);
    assert_eq!(
        asked(&effects),
        Some(&LinkedAsk::Connect {
            kind: "bluesky".into(),
            handle: Some("alice.bsky.social".into())
        })
    );
    assert!(
        input(&mut app, LinkedInput::Next).is_empty(),
        "one at a time"
    );
    let answer = |result: Result<String, String>| {
        Event::Linked(LinkedAnswer::Connect {
            kind: "bluesky".into(),
            result,
        })
    };
    app.apply(answer(Err("no such handle".into())));
    assert_eq!(app.state.linked.error.as_deref(), Some("no such handle"));
    assert!(app.state.linked.adding.is_some(), "to write it again");
    assert!(
        app.state.linked.notice.is_none(),
        "said in the dialog alone"
    );
    assert!(!input(&mut app, LinkedInput::Next).is_empty());
    let effects = app.apply(answer(Ok("https://bsky.social/x".into())));
    assert!(matches!(effects.as_slice(), [Effect::OpenPage(_)]));
    assert!(app.state.linked.adding.is_none());
    assert_eq!(app.state.linked.connecting.as_deref(), Some("bluesky"));
}

/// A domain is refused with the proof to put on it, which shows until
/// Verify finds it there.
#[test]
fn a_domain_shows_its_proof_and_then_links() {
    let mut app = discord_server();
    let _ = input(&mut app, LinkedInput::Connect("domain".into()));
    let _ = input(&mut app, LinkedInput::Type("nodots".into()));
    assert!(input(&mut app, LinkedInput::Next).is_empty());
    assert!(app.state.linked.error.is_some(), "not a domain");
    let _ = input(&mut app, LinkedInput::Type("https://Example.org/".into()));
    assert!(app.state.linked.error.is_none(), "written again");
    let domain = || LinkedAsk::Domain("example.org".into());
    let effects = input(&mut app, LinkedInput::Next);
    assert_eq!(asked(&effects), Some(&domain()));
    let refused = || Event::Linked(LinkedAnswer::Domain(Ok(Some("dh=1".into()))));
    app.apply(refused());
    assert!(matches!(
        &app.state.linked.adding,
        Some(Adding::Domain { typed, proof: Some(proof), by_file: false })
            if typed == "example.org" && proof == "dh=1"
    ));
    assert!(
        app.state.linked.error.is_none(),
        "the first time is no error"
    );
    let _ = input(&mut app, LinkedInput::OtherWay);
    assert!(matches!(
        &app.state.linked.adding,
        Some(Adding::Domain { by_file: true, .. })
    ));
    let effects = input(&mut app, LinkedInput::Next);
    assert_eq!(asked(&effects), Some(&domain()));
    app.apply(refused());
    assert!(app.state.linked.error.is_some(), "looked and not there");
    let _ = input(&mut app, LinkedInput::Back);
    assert!(matches!(
        &app.state.linked.adding,
        Some(Adding::Domain { typed, proof: None, .. }) if typed == "example.org"
    ));
    let _ = input(&mut app, LinkedInput::Next);
    let effects = app.apply(Event::Linked(LinkedAnswer::Domain(Ok(None))));
    assert!(app.state.linked.adding.is_none());
    assert_eq!(asked(&effects), Some(&LinkedAsk::Connections));
}

/// Discord tells of a connection made or changed elsewhere: the list read
/// follows, and one never read isn't.
#[test]
fn the_list_follows_discord_once_its_read() {
    let mut app = discord_server();
    let listed = |found: Vec<LinkedAccount>| Event::Linked(LinkedAnswer::Listed(found));
    app.apply(listed(vec![steam()]));
    assert!(app.state.linked.connections.value.is_none());
    let _ = input(&mut app, LinkedInput::LoadConnections);
    app.apply(Event::Linked(LinkedAnswer::Connections(Ok(vec![]))));
    app.apply(listed(vec![steam()]));
    assert_eq!(
        app.state.linked.connections.value.as_deref(),
        Some(&[steam()][..])
    );
}

/// A server a connection opens is joined once, and why not is said.
#[test]
fn joins_a_connections_server() {
    let mut app = discord_server();
    let _ = input(&mut app, LinkedInput::LoadConnections);
    let twitch = LinkedAccount {
        kind: "twitch".into(),
        servers: vec![LinkedServer {
            id: "77".into(),
            server: "discord:42".into(),
            name: "Streamer's".into(),
            icon: None,
            account: "streamer".into(),
        }],
        ..steam()
    };
    app.apply(Event::Linked(LinkedAnswer::Connections(Ok(vec![twitch]))));
    let join = || LinkedInput::Join("77".into());
    let effects = input(&mut app, join());
    assert_eq!(asked(&effects), Some(&LinkedAsk::Join("77".into())));
    assert!(input(&mut app, join()).is_empty(), "already joining");
    app.apply(Event::Linked(LinkedAnswer::Joined {
        id: "77".into(),
        result: Err("full".into()),
    }));
    assert_eq!(app.state.linked.notice.as_deref(), Some("full"));
    assert!(!input(&mut app, join()).is_empty(), "it can go again");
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
