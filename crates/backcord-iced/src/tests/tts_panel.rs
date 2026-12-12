//! Parla con Loquendo's panel: Ctrl+Shift+L opens and closes it, Escape
//! closes it, Enter says what's typed, one after another, and Up and Down
//! bring back what was said.

use backcord_core::tts_mic::Voice;
use iced::{
    Settings,
    keyboard::{self, Key, key},
};
use iced_test::{Simulator, selector::Candidate};

use super::preview;
use crate::{
    app::App,
    tts_panel::{Event, PANEL, Place, place, toggles, update},
};

fn panel_open(app: &App) -> bool {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.find(iced::widget::Id::new(PANEL)).is_ok()
}

/// The texts the window draws.
fn texts(app: &App) -> Vec<String> {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let mut texts = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = candidate {
            texts.push(content.to_owned());
        }
        None::<()>
    });
    texts
}

#[test]
fn ctrl_shift_l_toggles() {
    let none = keyboard::Modifiers::default();
    let both = keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT;
    let any = key::Physical::Unidentified(key::NativeCode::Unidentified);
    assert!(toggles(&Key::Character("l".into()), any, both));
    assert!(toggles(&Key::Character("L".into()), any, both));
    // A layout that puts another letter there: where L is.
    assert!(toggles(
        &Key::Character("x".into()),
        key::Physical::Code(key::Code::KeyL),
        both
    ));
    assert!(!toggles(
        &Key::Character("l".into()),
        any,
        keyboard::Modifiers::CTRL
    ));
    assert!(!toggles(
        &Key::Character("l".into()),
        any,
        both | keyboard::Modifiers::ALT
    ));
    assert!(!toggles(&Key::Character("l".into()), any, none));
    // Nothing else of the window's takes Ctrl+Shift+L.
    assert_eq!(
        crate::shortcuts::of(&Key::Character("l".into()), both),
        None
    );
}

#[test]
fn opens_by_its_keys_only_and_escape_closes_it() {
    let (mut app, _folder) = preview();
    assert!(!panel_open(&app), "closed at first");
    let _ = update(&mut app, Event::Toggle);
    assert!(app.tts_panel.open && panel_open(&app));
    assert!(texts(&app).iter().any(|text| text == "Speak with Loquendo"));
    let _ = update(&mut app, Event::Toggle);
    assert!(!panel_open(&app), "Ctrl+Shift+L again closes it");
    let _ = update(&mut app, Event::Toggle);
    // A keybind on the same keys right after doesn't close it again.
    let _ = update(&mut app, Event::Keybind);
    assert!(app.tts_panel.open);
    let _ = app.key(
        Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    );
    assert!(!app.tts_panel.open && !panel_open(&app), "Escape closes it");
}

#[test]
fn says_one_after_another_and_brings_them_back() {
    let (mut app, _folder) = preview();
    let _ = update(&mut app, Event::Toggle);
    // Off Windows Loquendo can't speak, and the panel says so.
    #[cfg(not(windows))]
    {
        assert_eq!(app.tts_panel.voice, Voice::Elsewhere);
        assert!(
            texts(&app)
                .iter()
                .any(|text| text == "Loquendo speaks on Windows only.")
        );
    }
    app.tts_panel.voice = Voice::Ready;
    // Out of a call it speaks here only, and says so.
    assert_eq!(place(&app), Place::Away);
    assert!(
        texts(&app)
            .iter()
            .any(|text| text.starts_with("You're not in a call"))
    );
    for said in ["ciao a tutti", "come va", "come va"] {
        let _ = update(&mut app, Event::Draft(said.into()));
        let _ = update(&mut app, Event::Speak);
        assert!(app.tts_panel.draft.is_empty(), "the field empties");
    }
    // Blank isn't said; the same twice is kept once.
    let _ = update(&mut app, Event::Draft("   ".into()));
    let _ = update(&mut app, Event::Speak);
    assert_eq!(app.tts_panel.history, ["ciao a tutti", "come va"]);
    let up = |app: &mut App| {
        let _ = app.key(
            Key::Named(key::Named::ArrowUp),
            keyboard::Modifiers::default(),
        );
        app.tts_panel.draft.clone()
    };
    let down = |app: &mut App| {
        let _ = app.key(
            Key::Named(key::Named::ArrowDown),
            keyboard::Modifiers::default(),
        );
        app.tts_panel.draft.clone()
    };
    let _ = update(&mut app, Event::Draft(String::new()));
    assert_eq!(up(&mut app), "come va");
    assert_eq!(up(&mut app), "ciao a tutti");
    assert_eq!(up(&mut app), "ciao a tutti", "the oldest stays");
    assert_eq!(down(&mut app), "come va");
    assert_eq!(down(&mut app), "", "past the newest, empty again");
    // Down with nothing brought back leaves what's being written.
    let _ = update(&mut app, Event::Draft("bozza".into()));
    assert_eq!(down(&mut app), "bozza", "the draft stays");
    let _ = update(&mut app, Event::Stop);
    backcord_core::tts_mic::stop();
}
