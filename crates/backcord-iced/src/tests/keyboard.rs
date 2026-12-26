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
