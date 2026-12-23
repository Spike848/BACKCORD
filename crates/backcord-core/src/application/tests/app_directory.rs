//! The App Directory: the newest search's answer shows, a page out of
//! range isn't asked, and Add opens the authorization dialog with the
//! app's install query, so nothing is added before its own Authorize.

use super::*;
use crate::application::DirectoryInput;
use crate::chat::{DirectoryAnswer, DirectoryAsk, DirectoryPage};

fn asked(effects: &[Effect]) -> Vec<DirectoryAsk> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::AppDirectory(ask))) => {
                Some(ask.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_directory_searches_pages_and_adds_through_the_authorization_dialog() {
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenDmScreen(DmScreen::Apps));
    assert_eq!(
        asked(&effects),
        [
            DirectoryAsk::Categories,
            DirectoryAsk::Search {
                query: String::new(),
                category: None,
                page: 1
            }
        ]
    );
    app.dispatch(Action::AppDirectory(DirectoryInput::Type("dice".into())));
    let effects = app.dispatch(Action::AppDirectory(DirectoryInput::Search));
    assert_eq!(
        asked(&effects),
        [DirectoryAsk::Search {
            query: "dice".into(),
            category: None,
            page: 1
        }]
    );
    // The first search's late answer doesn't show over the second's.
    app.apply(Event::AppDirectory(DirectoryAnswer::Searched {
        query: String::new(),
        category: None,
        page: 1,
        result: Ok(DirectoryPage::default()),
    }));
    assert!(app.state.app_directory.results.value.is_none());
    let dicey = crate::chat::DirectoryListing {
        id: "42".into(),
        name: "Dicey".into(),
        ..Default::default()
    };
    app.apply(Event::AppDirectory(DirectoryAnswer::Searched {
        query: "dice".into(),
        category: None,
        page: 1,
        result: Ok(DirectoryPage {
            apps: vec![dicey.clone()],
            pages: 2,
        }),
    }));
    assert_eq!(
        app.state
            .app_directory
            .results
            .value
            .as_ref()
            .unwrap()
            .apps
            .len(),
        1
    );
    assert!(
        asked(&app.dispatch(Action::AppDirectory(DirectoryInput::Page(3)))).is_empty(),
        "past the last page"
    );
    let effects = app.dispatch(Action::AppDirectory(DirectoryInput::Open(Some(
        "42".into(),
    ))));
    assert_eq!(asked(&effects), [DirectoryAsk::App("42".into())]);
    app.apply(Event::AppDirectory(DirectoryAnswer::App {
        id: "42".into(),
        result: Box::new(Ok(crate::chat::DirectoryApp {
            listing: dicey,
            install: backcord_discord::app_directory::Install {
                server: Some((vec!["bot".into()], 8)),
                account: None,
                custom_url: None,
            },
            links: vec![("Website".into(), "https://dicey.example".into())],
            ..Default::default()
        })),
    }));
    // Not to the account: it doesn't install there.
    let effects = app.dispatch(Action::AppDirectory(DirectoryInput::Add { account: true }));
    assert!(app.state.oauth.is_none() && effects.is_empty());
    app.dispatch(Action::AppDirectory(DirectoryInput::Add { account: false }));
    assert_eq!(
        app.state
            .oauth
            .as_ref()
            .and_then(|dialog| dialog.query.as_deref()),
        Some("client_id=42&scope=bot&permissions=8&integration_type=0")
    );
    // Its own links open; another address doesn't.
    let opened = app.dispatch(Action::AppDirectory(DirectoryInput::Link(
        "https://dicey.example".into(),
    )));
    assert!(matches!(opened.as_slice(), [Effect::OpenPage(_)]));
    assert!(
        app.dispatch(Action::AppDirectory(DirectoryInput::Link(
            "https://evil.example".into()
        )))
        .is_empty()
    );
}

#[test]
fn a_page_keeps_the_words_searched_and_a_failed_one_is_asked_again() {
    let mut app = discord_server();
    app.dispatch(Action::OpenDmScreen(DmScreen::Apps));
    app.dispatch(Action::AppDirectory(DirectoryInput::Type("dice".into())));
    app.dispatch(Action::AppDirectory(DirectoryInput::Search));
    app.apply(Event::AppDirectory(DirectoryAnswer::Searched {
        query: "dice".into(),
        category: None,
        page: 1,
        result: Ok(DirectoryPage {
            apps: vec![],
            pages: 2,
        }),
    }));
    // Typed since and not sent, it isn't what the next page is of.
    app.dispatch(Action::AppDirectory(DirectoryInput::Type("cards".into())));
    let second = DirectoryAsk::Search {
        query: "dice".into(),
        category: None,
        page: 2,
    };
    let effects = app.dispatch(Action::AppDirectory(DirectoryInput::Page(2)));
    assert_eq!(asked(&effects), std::slice::from_ref(&second));
    app.apply(Event::AppDirectory(DirectoryAnswer::Searched {
        query: "dice".into(),
        category: None,
        page: 2,
        result: Err("offline".into()),
    }));
    let effects = app.dispatch(Action::AppDirectory(DirectoryInput::Retry));
    assert_eq!(asked(&effects), [second]);
}
