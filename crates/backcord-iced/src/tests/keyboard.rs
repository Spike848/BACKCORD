//! The window by its keys alone: Tab walked through what it holds, the tasks
//! that move the keys run on the widgets as iced's runtime runs them, and
//! the widgets' state kept from one key to the next.

use std::sync::Arc;

use backcord_core::chat::ChatMessage;
use iced::{
    Rectangle, Task,
    advanced::widget::{
        Id, Operation,
        operation::{Focusable, Outcome},
    },
    futures::{StreamExt, executor::block_on},
    keyboard::{self, key},
    mouse,
};
use iced_runtime::{
    Action,
    user_interface::{Cache, UserInterface},
};

use super::{change, preview};
use crate::{
    app::{App, Message},
    widgets::press,
};

/// The control with the keys, by its words.
#[derive(Default)]
struct Held {
    said: String,
    held: Option<String>,
}

impl Operation for Held {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(said) = state.downcast_ref::<press::Said>() {
            self.said.clone_from(&said.words);
        }
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        let said = std::mem::take(&mut self.said);
        if state.is_focused() {
            self.held = Some(said);
        }
    }
}

/// The window with its widgets' state, as keys are pressed in it.
struct Keys {
    app: App,
    cache: Option<Cache>,
    renderer: iced::Renderer,
}

impl Keys {
    fn new(app: App) -> Self {
        let renderer = block_on(<iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ))
        .expect("a renderer");
        Self {
            app,
            cache: Some(Cache::default()),
            renderer,
        }
    }

    /// Runs `operation` and what it leads to on the window's widgets.
    fn operate(&mut self, operation: Box<dyn Operation>) {
        let cache = self.cache.take().expect("the widgets' state");
        let mut ui = UserInterface::build(
            self.app.view(),
            self.app.shell.frame,
            cache,
            &mut self.renderer,
        );
        let mut next = Some(operation);
        while let Some(mut operation) = next.take() {
            ui.operate(&self.renderer, operation.as_mut());
            if let Outcome::Chain(more) = operation.finish() {
                next = Some(more);
            }
        }
        self.cache = Some(ui.into_cache());
    }

    /// Runs what `task` does to the widgets, and nothing else it does.
    fn run(&mut self, task: Task<Message>) {
        let Some(mut actions) = iced_runtime::task::into_stream(task) else {
            return;
        };
        while let Some(action) = block_on(actions.next()) {
            if let Action::Widget(operation) = action {
                self.operate(operation);
            }
        }
    }

    /// Presses `named`: a widget has it first, then the window, as its
    /// subscription hands it on.
    fn press(&mut self, named: key::Named) {
        let key = keyboard::Key::Named(named);
        let modifiers = keyboard::Modifiers::default();
        let mut messages = Vec::new();
        let cache = self.cache.take().expect("the widgets' state");
        let mut ui = UserInterface::build(
            self.app.view(),
            self.app.shell.frame,
            cache,
            &mut self.renderer,
        );
        let (_, statuses) = ui.update(
            &[iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key.clone(),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers,
                repeat: false,
                text: None,
            })],
            mouse::Cursor::Unavailable,
            &mut self.renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        self.cache = Some(ui.into_cache());
        let taken = statuses.contains(&iced::event::Status::Captured);
        for message in messages {
            let _ = self.app.update(message);
        }
        if !taken {
            let task = self.app.update(Message::Key(key, modifiers));
            self.run(task);
        }
    }

    /// The words of the control with the keys.
    fn held(&mut self) -> Option<String> {
        let cache = self.cache.take().expect("the widgets' state");
        let mut ui = UserInterface::build(
            self.app.view(),
            self.app.shell.frame,
            cache,
            &mut self.renderer,
        );
        let mut held = Held::default();
        ui.operate(&self.renderer, &mut held);
        self.cache = Some(ui.into_cache());
        held.held
    }

    /// Tab until it's on the control named `words`.
    #[track_caller]
    fn tab_to(&mut self, words: &str) {
        for _ in 0..40 {
            self.press(key::Named::Tab);
            if self.held().is_some_and(|held| held.contains(words)) {
                return;
            }
        }
        panic!("Tab never reaches {words}: {:?}", super::keyed(&self.app));
    }
}

/// Tab goes through a dialog's controls in the order they're drawn and
/// round to the first; Space ticks its box, and Enter presses its button.
#[test]
fn a_dialog_is_walked_by_tab_and_answered_with_space_and_enter() {
    let (mut app, _folder) = preview();
    app.leaving = Some("https://example.org/page".into());
    let controls: Vec<String> = super::keyed(&app)
        .into_iter()
        .filter(|(_, _, topmost)| *topmost)
        .map(|(words, ..)| words)
        .collect();
    assert!(controls.len() >= 3, "a tick and two buttons: {controls:?}");
    let mut keys = Keys::new(app);
    for words in controls.iter().chain(controls.first()) {
        keys.press(key::Named::Tab);
        assert_eq!(keys.held().as_ref(), Some(words));
    }
    assert!(!keys.app.trust_leaving);
    keys.tab_to("example.org");
    keys.press(key::Named::Space);
    assert!(keys.app.trust_leaving, "ticked");
    assert!(keys.held().is_some(), "the keys stay on it");
    keys.press(key::Named::Space);
    assert!(!keys.app.trust_leaving, "and back");
    keys.tab_to("Go back");
    keys.press(key::Named::Enter);
    assert!(keys.app.leaving.is_none(), "answered");
}

/// The composer's emoji picker, its search with the keys or not.
fn emoji_picker() -> (Keys, tempfile::TempDir) {
    use crate::picker::{Tab, Target};
    let (mut app, folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    assert!(app.win.picker.is_open());
    (Keys::new(app), folder)
}

/// Tab goes to the picker's skin tones and its rail, which is one stop with
/// Up and Down among its sections; a section jumped to keeps the keys.
#[test]
fn the_pickers_tones_and_rail_are_reached_by_keys() {
    let (mut keys, _folder) = emoji_picker();
    keys.tab_to("Select emoji skin tone");
    keys.press(key::Named::Enter);
    keys.tab_to("Medium skin tone");
    assert_eq!(press::held(), Some(press::Role::Option { chosen: false }));
    keys.press(key::Named::Enter);
    assert_eq!(keys.app.layout.prefs.skin_tone, 3);
    let on_rail = || matches!(press::held(), Some(press::Role::Page { .. }));
    for _ in 0..40 {
        if on_rail() {
            break;
        }
        keys.press(key::Named::Tab);
    }
    assert!(on_rail(), "{:?}", super::keyed(&keys.app));
    let first = keys.held().expect("a section");
    keys.press(key::Named::ArrowDown);
    let second = keys.held().expect("the next section");
    assert!(on_rail());
    assert_ne!(first, second);
    keys.press(key::Named::Enter);
    assert_eq!(keys.held(), Some(second), "it keeps the keys");
    keys.press(key::Named::Tab);
    assert!(!on_rail(), "one stop: {:?}", keys.held());
}

/// The tile the arrows chose has its star and its section's heading among
/// what Tab goes to, and no other tile has.
#[test]
fn the_chosen_emojis_star_and_heading_are_reached_by_keys() {
    let (mut keys, _folder) = emoji_picker();
    let named = |keys: &Keys, words: &str| {
        let met = super::keyed(&keys.app);
        met.iter().filter(|(said, ..)| said.contains(words)).count()
    };
    assert_eq!(named(&keys, "Add to Favorites"), 0);
    keys.press(key::Named::ArrowDown);
    let chosen = |keys: &Keys| {
        keys.app
            .win
            .picker
            .get()
            .and_then(|picker| picker.pointed())
    };
    assert!(chosen(&keys).is_some());
    assert_eq!(named(&keys, "Add to Favorites"), 1);
    assert_eq!(named(&keys, "Collapse, "), 1);
    keys.tab_to("Add to Favorites");
    assert!(chosen(&keys).is_some(), "still chosen");
    keys.tab_to("Collapse, ");
    keys.press(key::Named::Enter);
    assert_eq!(keys.app.layout.prefs.folded_picker.len(), 1, "folded");
}

/// Typing with one of the picker's controls held goes on in its search, and
/// Escape closes it.
#[test]
fn typing_from_a_pickers_control_searches_and_escape_closes_it() {
    let (mut keys, _folder) = emoji_picker();
    let height = |keys: &Keys| {
        let picker = keys.app.win.picker.get().expect("open");
        picker.emoji_tab().expect("the emoji").height()
    };
    let whole = height(&keys);
    keys.tab_to("Select emoji skin tone");
    let task = keys.app.key_writing(
        keyboard::Key::Character("joy".into()),
        keyboard::Modifiers::default(),
        Some("joy"),
    );
    keys.run(task);
    assert!(height(&keys) < whole, "written in the search");
    assert!(press::held().is_none(), "which has the keys again");
    keys.tab_to("Select emoji skin tone");
    keys.press(key::Named::Escape);
    assert!(!keys.app.win.picker.is_open());
}

/// Tab past a menu's last row goes to its quick reactions, among which Left
/// and Right go, and then round to the first row; Down goes back to the rows.
#[test]
fn tab_goes_from_a_menus_rows_to_its_quick_reactions_and_back() {
    use crate::menus::{Menu, MenuAct, MenuRow};
    let (mut app, _folder) = preview();
    let row = |label: &'static str| MenuRow::plain(MenuAct::CopyText, label);
    app.win.menu = Some(Menu {
        item: Some("nothing".into()),
        reactions: vec!["👍".into(), "😂".into()],
        ..Menu::new(iced::Point::new(200.0, 120.0), vec![row("One"), row("Two")])
    });
    let mut keys = Keys::new(app);
    let at = |keys: &Keys| {
        let menu = keys.app.win.menu.as_ref().expect("the menu stays");
        (menu.lit, menu.part)
    };
    for (lit, part) in [
        (Some(0), None),
        (Some(1), None),
        (None, Some(0)),
        (None, Some(1)),
        (Some(0), None),
    ] {
        keys.press(key::Named::Tab);
        assert_eq!(at(&keys), (lit, part));
        let held = keys.held();
        assert_eq!(held.is_some(), part.is_some(), "{held:?}");
        assert!(held.is_none_or(|held| held.contains("React with")));
    }
    // Shift+Tab from the first row goes to the last of them.
    keys.app.modifiers = keyboard::Modifiers::SHIFT;
    keys.press(key::Named::Tab);
    keys.app.modifiers = keyboard::Modifiers::default();
    assert_eq!(at(&keys), (None, Some(1)));
    keys.press(key::Named::ArrowLeft);
    assert_eq!(at(&keys), (None, Some(0)));
    keys.press(key::Named::ArrowLeft);
    assert_eq!(at(&keys), (None, Some(0)), "no further");
    keys.press(key::Named::ArrowDown);
    assert_eq!(at(&keys), (Some(0), None));
    assert_eq!(keys.held(), None, "the row's again");
}

/// Tab goes through every place of someone's sliders once before it's back
/// at the rows: as many as `volume_controls` counts.
#[test]
fn tab_goes_through_someones_volumes_in_their_menu() {
    use crate::{
        call::{Volumes, popups::person},
        menus::{Menu, MenuAct, MenuRow},
    };
    for (live, only_stream, sharpness) in [
        (false, false, None),
        (true, false, Some(50)),
        (true, true, Some(50)),
    ] {
        let (mut app, _folder) = preview();
        app.win.menu = Some(Menu {
            volumes: Some(Volumes {
                person: "keys-bob".into(),
                name: "Bob".into(),
                live,
                voice: 100,
                stream: 100,
                only_stream,
                pitch: person::PITCH_OFF,
                sharpness,
                ai_strength: None,
            }),
            ..Menu::new(
                iced::Point::new(200.0, 60.0),
                vec![MenuRow::plain(MenuAct::CopyText, "One")],
            )
        });
        let mut keys = Keys::new(app);
        let menu = |keys: &Keys| keys.app.win.menu.as_ref().map(|menu| (menu.lit, menu.part));
        keys.press(key::Named::Tab);
        assert_eq!(menu(&keys), Some((Some(0), None)));
        let mut rounds = Vec::new();
        for _ in 0..2 {
            let mut held = Vec::new();
            loop {
                keys.press(key::Named::Tab);
                if menu(&keys) == Some((Some(0), None)) {
                    break;
                }
                held.push(keys.held().expect("one of the sliders"));
                assert!(held.len() < 20, "never back: {held:?}");
            }
            rounds.push(held);
        }
        assert!(rounds[0].len() >= 2, "{rounds:?}");
        assert_eq!(rounds[0], rounds[1], "each round is the same places");
        let mut met = super::keyed(&keys.app);
        met.retain(|(said, ..)| rounds[0].contains(said));
        assert!(!met.is_empty(), "named: {rounds:?}");
    }
}

/// Someone in a voice channel's row has the keys as any row of the list.
#[test]
fn people_in_voice_are_rows_to_the_keys() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "lounge")
            .expect("Lounge");
        Arc::make_mut(room).people = vec![backcord_core::chat::VoicePerson {
            id: "keys-dave".into(),
            name: "Dave by keys".into(),
            ..Default::default()
        }];
    });
    crate::widgets::motion::set_reduce_motion(true);
    let met = super::keyed(&app);
    crate::widgets::motion::set_reduce_motion(false);
    let row = met.iter().find(|(said, ..)| said == "Dave by keys");
    assert!(
        matches!(row, Some((_, press::Role::Row { .. }, _))),
        "{met:?}"
    );
}

/// F6 in Settings did nothing, so nothing showed where the keys were: it
/// goes to the page open in the list, into the page, and back.
#[test]
fn f6_goes_between_settings_list_and_its_page() {
    use crate::settings::{Event, Section};
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Accessibility)));
    let mut keys = Keys::new(app);
    keys.press(key::Named::F6);
    let selected = Some(press::Role::Page { selected: true });
    assert_eq!(press::held(), selected, "{:?}", keys.held());
    keys.press(key::Named::F6);
    assert!(keys.held().is_some(), "on the page");
    let held = press::held();
    assert!(
        held.is_some() && !matches!(held, Some(press::Role::Page { .. })),
        "{held:?}"
    );
    keys.press(key::Named::F6);
    assert_eq!(press::held(), selected, "and back");
}

/// Tab from the message stepped on goes among what's in it alone, its links
/// too, and Escape leaves the message the one stepped on.
#[test]
fn tab_goes_into_the_message_stepped_on() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "m0".into(),
            author: "Sam".into(),
            body: "look at https://example.org/page".into(),
            timestamp: 1,
            ..Default::default()
        })]);
    });
    app.keyed = Some("m0".into());
    let mut keys = Keys::new(app);
    keys.tab_to("example.org");
    assert_eq!(press::held(), Some(press::Role::Link));
    assert_eq!(keys.app.keyed.as_deref(), Some("m0"));
    keys.press(key::Named::Escape);
    assert_eq!(keys.held(), None, "let go of");
    assert_eq!(keys.app.keyed.as_deref(), Some("m0"), "still stepped on");
}
