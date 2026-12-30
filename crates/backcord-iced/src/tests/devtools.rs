//! DevTools: F12 and Ctrl+Shift+I toggle it; its tabs show what was
//! kept, searched and filtered; secrets never show in a payload or a
//! request; its texts stay inside the panel.

use backcord_core::{
    backcord_discord::devtools::{self as kept, Kind, Source},
    held::Row,
};
use iced::{
    Rectangle, Settings, Size,
    keyboard::{self, Key, key},
};
use iced_test::{Simulator, selector::Candidate};
use serde_json::json;

use super::preview;
use crate::{
    app::App,
    devtools::{Event, PANEL, Tab, WIDTH, is_new, toggles, update},
};

/// The window is drawn again for something new once, and not while nothing
/// comes.
#[test]
fn the_panels_clock_says_only_whats_new() {
    let seen = std::sync::atomic::AtomicU64::new(0);
    let told = [0, 1, 1, 5, 5, 5, 6].map(|changes| is_new(&seen, changes));
    assert_eq!(told, [false, true, false, true, false, false, true]);
}

/// The texts the panel draws, and its bounds.
fn panel_texts(app: &App) -> (Rectangle, Vec<(String, Rectangle)>) {
    let window = Rectangle::with_size(app.shell.frame);
    let mut ui = Simulator::with_size(Settings::default(), window.size(), app.view());
    let panel = iced::widget::Id::new(PANEL);
    let mut bounds = None;
    let mut texts = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds: found,
                ..
            } if *id == panel => bounds = Some(found),
            Candidate::Text {
                content,
                bounds: found,
                ..
            } if bounds.is_some() => {
                if let Some(shown) = candidate.visible_bounds()
                    && shown.width > 0.0
                    && shown.height > 0.0
                {
                    texts.push((content.to_owned(), found));
                }
            }
            _ => {}
        }
        None::<()>
    });
    (bounds.expect("the panel"), texts)
}

fn shown(app: &App) -> Vec<String> {
    panel_texts(app)
        .1
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

fn showing(app: &App, words: &str) -> bool {
    shown(app).iter().any(|text| text.contains(words))
}

fn panel_open(app: &App) -> bool {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.find(iced::widget::Id::new(PANEL)).is_ok()
}

#[test]
fn f12_and_ctrl_shift_i_toggle() {
    let none = keyboard::Modifiers::default();
    let both = keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT;
    let any = key::Physical::Unidentified(key::NativeCode::Unidentified);
    assert!(toggles(&Key::Named(key::Named::F12), any, none));
    assert!(toggles(&Key::Character("I".into()), any, both));
    assert!(toggles(&Key::Character("i".into()), any, both));
    // A layout that puts another letter there: where I is.
    assert!(toggles(
        &Key::Character("x".into()),
        key::Physical::Code(key::Code::KeyI),
        both
    ));
    assert!(!toggles(
        &Key::Character("i".into()),
        any,
        keyboard::Modifiers::CTRL
    ));
    assert!(!toggles(&Key::Character("i".into()), any, none));
    assert!(!toggles(&Key::Named(key::Named::F11), any, none));
}

#[test]
fn its_tabs_show_what_was_kept_searched_filtered_and_without_secrets() {
    // The only test that opens and closes it, as what's kept is the
    // process's.
    let (mut app, _folder) = preview();
    assert!(!panel_open(&app), "closed at first");
    let _ = update(&mut app, Event::Toggle);
    assert!(app.devtools.open && panel_open(&app));
    assert!(showing(&app, "DevTools"));
    for tab in ["Events", "Dispatcher", "Network", "Stores"] {
        assert!(shown(&app).iter().any(|text| text == tab), "the {tab} tab");
    }
    let _ = update(&mut app, Event::Toggle);
    assert!(!panel_open(&app), "F12 again closes it");
    let _ = update(&mut app, Event::Toggle);
    let _ = update(&mut app, Event::Close);
    assert!(!panel_open(&app), "and its close");
    let _ = update(&mut app, Event::Toggle);
    assert!(kept::is_open());

    // Events: searched by name, filtered by their chips.
    kept::event(
        Kind::Event,
        "devtools_ui_alpha",
        "Test",
        &[("token", "SECRET-ALPHA".into()), ("device", "Mic".into())],
    );
    kept::event(Kind::Impression, "devtools_ui_beta", "Test", &[]);
    let _ = update(&mut app, Event::Search("devtools_ui".into()));
    assert!(showing(&app, "devtools_ui_alpha") && showing(&app, "devtools_ui_beta"));
    let _ = update(&mut app, Event::Search("devtools_ui_alpha".into()));
    assert!(showing(&app, "devtools_ui_alpha") && !showing(&app, "devtools_ui_beta"));
    let alpha = kept::events()
        .into_iter()
        .rev()
        .find(|event| event.name == "devtools_ui_alpha")
        .expect("kept");
    let _ = update(&mut app, Event::Expand(alpha.id));
    assert!(showing(&app, "device: Mic"), "its properties, opened");
    assert!(!showing(&app, "SECRET-ALPHA"), "and never a secret's");
    let _ = update(&mut app, Event::Search("devtools_ui".into()));
    let _ = update(&mut app, Event::Chip(1));
    assert!(
        showing(&app, "devtools_ui_alpha") && !showing(&app, "devtools_ui_beta"),
        "impressions off"
    );
    let _ = update(&mut app, Event::Chip(0));
    assert!(!showing(&app, "devtools_ui_alpha"), "events off");

    // Dispatcher: the payload pretty-printed, its token hidden.
    let _ = update(&mut app, Event::Tab(Tab::Dispatcher));
    let _ = update(&mut app, Event::Search("DEVTOOLS_UI_IDENTIFY".into()));
    kept::message(
        Source::GatewayOut,
        "DEVTOOLS_UI_IDENTIFY".into(),
        None,
        Some(2),
        321,
        Some(
            &json!({"token": "SECRET-GATEWAY-TOKEN", "session_id": "abcdefgh1234", "properties": {"os": "Linux"}}),
        ),
    );
    assert!(showing(&app, "DEVTOOLS_UI_IDENTIFY"));
    let identify = kept::messages()
        .into_iter()
        .rev()
        .find(|message| message.name == "DEVTOOLS_UI_IDENTIFY")
        .expect("kept");
    let _ = update(&mut app, Event::Expand(identify.id));
    assert!(showing(&app, "\"os\": \"Linux\""), "{:?}", shown(&app));
    assert!(showing(&app, kept::HIDDEN));
    assert!(showing(&app, "…1234"), "the session id's tail");
    assert!(!showing(&app, "SECRET-GATEWAY-TOKEN") && !showing(&app, "abcdefgh"));
    let _ = update(&mut app, Event::Search("NO_SUCH_EVENT_ANYWHERE".into()));
    assert!(!showing(&app, "DEVTOOLS_UI_IDENTIFY"));

    // Network: the headers and bodies, their secrets hidden.
    let _ = update(&mut app, Event::Tab(Tab::Network));
    let _ = update(&mut app, Event::Search("devtools-ui-test".into()));
    let id = kept::request(kept::Request {
        method: "POST".into(),
        host: "discord.com".into(),
        path: "/api/v9/devtools-ui-test/123".into(),
        request_headers: kept::headers([
            ("authorization", b"SECRET-HTTP-TOKEN".as_slice()),
            ("x-test", b"plain".as_slice()),
        ]),
        request_body: kept::body(br#"{"password":"SECRET-PASSWORD","content":"hello"}"#),
        ..kept::Request::default()
    });
    kept::answered(id, |request| {
        request.status = Some(200);
        request.millis = Some(42);
        request.remaining = Some("4".into());
        request.response_body = kept::body(br#"{"token":"SECRET-ANSWER","id":"1"}"#);
    });
    assert!(showing(&app, "/api/v9/devtools-ui-test/123") && showing(&app, "42 ms"));
    let _ = update(&mut app, Event::Expand(id));
    assert!(
        showing(&app, "x-test: plain") && showing(&app, "hello"),
        "{:?}",
        shown(&app)
    );
    assert!(showing(&app, &format!("authorization: {}", kept::HIDDEN)));
    for secret in ["SECRET-HTTP-TOKEN", "SECRET-PASSWORD", "SECRET-ANSWER"] {
        assert!(!showing(&app, secret), "{secret} shown");
    }

    // Stores: what the app holds now.
    let _ = update(&mut app, Event::Search(String::new()));
    let _ = update(&mut app, Event::Tab(Tab::Stores));
    assert!(showing(&app, "Guilds and channels") && showing(&app, "Servers:"));
    let _ = update(&mut app, Event::Fold("Guilds and channels"));
    assert!(!showing(&app, "Servers:"), "folded");
    let _ = update(&mut app, Event::Search("friends".into()));
    assert!(showing(&app, "Friends:") && !showing(&app, "Muted:"));

    // Playground: Phoenix's type scale and the attachment pages, searched.
    let _ = update(&mut app, Event::Search(String::new()));
    let _ = update(&mut app, Event::Tab(Tab::Playground));
    assert!(showing(&app, "heading-xl/semibold") && showing(&app, "24/32 · 600"));
    let _ = update(&mut app, Event::Search("file-type-pdf".into()));
    assert!(showing(&app, "file-type-pdf") && !showing(&app, "heading-xl/semibold"));

    // Experiments: a tab only once READY assigned some.
    kept::ready(&json!({"experiments": [[4_130_837_190u64, 7, 2, 0, 3]]}));
    let _ = update(&mut app, Event::Search(String::new()));
    let _ = update(&mut app, Event::Tab(Tab::Experiments));
    assert!(showing(&app, "Experiments") && showing(&app, "4130837190"));

    // The trash empties the tab's list.
    let _ = update(&mut app, Event::Tab(Tab::Network));
    let _ = update(&mut app, Event::Clear);
    assert!(kept::requests().iter().all(|request| request.id != id));
}

#[test]
fn its_texts_stay_inside_the_panel() {
    let (mut app, _folder) = preview();
    // Open as drawn, without touching what the gateways keep.
    app.devtools.open = true;
    app.devtools.chips = [true; 3];
    kept::event(
        Kind::Event,
        "devtools_ui_a_long_event_name_that_has_to_wrap_somewhere_inside",
        "A location with a long name too",
        &[("reason", "word ".repeat(80))],
    );
    let long = kept::events().into_iter().last().expect("kept");
    app.devtools.expanded = Some(long.id);
    app.devtools.memory.rows = std::sync::Arc::new(vec![
        Row::new("Chat", "Messages of the channels kept", 5_000_000, 4321),
        Row::new("Graphics card", "a_long_label_".repeat(12), 7_000, 1).part(),
    ]);
    for frame in [Size::new(1120.0, 760.0), Size::new(560.0, 600.0)] {
        app.shell.frame = frame;
        for tab in [
            Tab::Events,
            Tab::Dispatcher,
            Tab::Network,
            Tab::Stores,
            Tab::Playground,
        ] {
            app.devtools.tab = tab;
            let (panel, texts) = panel_texts(&app);
            assert!(panel.width <= WIDTH + 0.5, "{} wide", panel.width);
            assert!(
                panel.x >= 0.0 && panel.x + panel.width <= frame.width + 0.5,
                "{panel:?} in {frame:?}"
            );
            assert!(!texts.is_empty());
            for (text, bounds) in texts {
                assert!(
                    bounds.x >= panel.x - 0.5
                        && bounds.x + bounds.width <= panel.x + panel.width + 0.5,
                    "{tab:?} at {frame:?}: {text:?} at {bounds:?} spills out of {panel:?}"
                );
            }
        }
    }
}

#[test]
fn stores_shows_where_the_memory_is() {
    let (mut app, _folder) = preview();
    app.devtools.open = true;
    app.devtools.tab = Tab::Stores;
    app.devtools.search = "where the memory is".into();
    assert!(!showing(&app, "Where the memory is"), "nothing read yet");
    app.devtools.memory.rows = std::sync::Arc::new(vec![
        Row::new("Chat", "Messages of the channels kept", 5_000_000, 4321),
        Row::new("Graphics card", "image atlas", 7_000, 1).part(),
    ]);
    for words in [
        "Where the memory is",
        "Messages of the channels kept",
        "5.0 MB",
        "4321",
        "image atlas",
    ] {
        assert!(showing(&app, words), "{words}");
    }
    app.devtools.search = "channels kept".into();
    assert!(showing(&app, "4321") && !showing(&app, "image atlas"));
    app.devtools.folded.insert("Where the memory is");
    assert!(showing(&app, "Where the memory is") && !showing(&app, "4321"));
}
